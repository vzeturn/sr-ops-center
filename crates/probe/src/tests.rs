//! Against real sockets on 127.0.0.1, because this is where a protocol is read.

use crate::{Ask, Heard, MODULE, forget, reach, store};
use base::{
    Ctx, DAY, Lang, MINUTE, db,
    desk::{Answer, Done, Fields, Visit},
    job::Work,
    rusqlite::{Connection, params},
    user::{Role, Way, Who},
};
use std::{net::SocketAddr, sync::Arc};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, UdpSocket},
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, crypto::aws_lc_rs::default_provider, pki_types::PrivateKeyDer},
};

async fn answer<S: AsyncReadExt + AsyncWriteExt + Unpin>(mut s: S) {
    let mut had = Vec::new();
    while !had.windows(4).any(|w| w == b"\r\n\r\n") {
        if !s.read_buf(&mut had).await.is_ok_and(|n| n > 0) {
            return;
        }
    }
    let head = String::from_utf8_lossy(&had);
    let (status, more, body) = match head.split(' ').nth(1).unwrap_or("") {
        "/" => ("200 OK", "", "hello intranet"),
        "/go" => ("302 Found", "Location: /\r\n", ""),
        "/round" => ("302 Found", "Location: /round\r\n", ""),
        _ => ("500 Internal Server Error", "", "broken"),
    };
    let all = format!("HTTP/1.1 {status}\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    let _ = s.write_all(all.as_bytes()).await;
    let _ = s.shutdown().await;
}

async fn door() -> (TcpListener, u16) {
    let door = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = door.local_addr().unwrap().port();
    (door, port)
}

fn english(h: &Heard) -> String {
    h.ok.as_ref().err().map(|why| why.1.clone()).unwrap_or_default()
}

#[tokio::test]
async fn a_web_page_and_a_port() {
    let (door, port) = door().await;
    tokio::spawn(async move {
        while let Ok((s, _)) = door.accept().await {
            tokio::spawn(answer(s));
        }
    });
    let web = |path: &str, expect: &str, status: u16| Ask {
        kind: "web".into(),
        target: format!("http://127.0.0.1:{port}{path}"),
        expect: expect.into(),
        status,
        ..Ask::default()
    };
    for good in [web("/", "intranet", 0), web("/go", "hello", 0), web("/go", "", 302)] {
        let heard = reach::look(&good).await;
        assert!(heard.ok.is_ok(), "{} {}", good.target, english(&heard));
    }
    assert!(english(&reach::look(&web("/", "not there", 0)).await).contains("does not contain"));
    assert!(english(&reach::look(&web("/bad", "", 0)).await).contains("500"));
    assert!(english(&reach::look(&web("/round", "", 0)).await).contains("more than 5 times"));

    let open = Ask { kind: "port".into(), target: "127.0.0.1".into(), port, ..Ask::default() };
    assert!(reach::look(&open).await.ok.is_ok());
    let (gone, closed) = self::door().await;
    drop(gone);
    assert!(english(&reach::look(&Ask { port: closed, ..open }).await).contains("could not be opened"));

    for refused in ["169.254.169.254", "::ffff:169.254.169.254", "fe80::1", "0.0.0.0", "224.0.0.1"] {
        assert!(!reach::allowed(refused.parse().unwrap()), "{refused}");
    }
    assert!(reach::allowed("192.0.2.7".parse().unwrap()));
}

/// A name server that answers once per question with what `reply` makes of the good answer.
async fn names(reply: fn(Vec<u8>) -> Vec<u8>) -> SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let here = socket.local_addr().unwrap();
    tokio::spawn(async move {
        let mut b = [0; 512];
        while let Ok((n, from)) = socket.recv_from(&mut b).await {
            let mut all = b[..n].to_vec();
            (all[2], all[3], all[7]) = (0x81, 0x80, 1);
            // The name of the question again, type as asked, class IN, one minute.
            let kind = all[n - 3];
            all.extend([0xC0, 0x0C, 0, kind, 0, 1, 0, 0, 0, 60]);
            match kind {
                1 => all.extend([0, 4, 192, 0, 2, 7]),
                // A mail exchanger whose name points at itself.
                _ => {
                    let at = all.len() + 4;
                    all.extend([0, 4, 0, 10, 0xC0, at as u8]);
                }
            }
            let _ = socket.send_to(&reply(all), from).await;
        }
    });
    here
}

#[tokio::test]
async fn a_name_asked_and_answers_that_are_broken() {
    let ask = |server: SocketAddr, record: &str, expect: &str| Ask {
        kind: "dns".into(),
        target: "intranet.example".into(),
        server: server.to_string(),
        record: record.into(),
        expect: expect.into(),
        ..Ask::default()
    };
    let good = names(|a| a).await;
    let heard = reach::look(&ask(good, "A", "192.0.2.7")).await;
    assert!(heard.ok.is_ok(), "{}", english(&heard));
    assert!(english(&reach::look(&ask(good, "A", "192.0.2.8")).await).contains("not among the answers"));
    assert!(reach::look(&ask(good, "MX", "")).await.ok.is_err(), "a pointer to itself");
    let cut = names(|a| a[..a.len() - 3].to_vec()).await;
    assert!(reach::look(&ask(cut, "A", "")).await.ok.is_err(), "cut off");
    // Every shorter piece of an answer is refused or read, never a panic.
    let question = crate::dns::query(7, "intranet.example", 15).unwrap();
    let mut whole = question.clone();
    (whole[2], whole[7]) = (0x81, 1);
    whole.extend([0xC0, 0x0C, 0, 15, 0, 1, 0, 0, 0, 60, 0, 4, 0, 10, 0xC0, 0x0C]);
    for n in 0..whole.len() {
        let _ = crate::dns::read(&whole[..n], 7, 15);
    }
    assert!(crate::dns::read(&whole, 7, 15).is_ok());
}

/// A TLS server for `name` whose certificate ends in `days` days.
async fn secured(name: &str, days: i64) -> u16 {
    let key = rcgen::KeyPair::generate().unwrap();
    let mut params = rcgen::CertificateParams::new(vec![name.into()]).unwrap();
    params.not_after = time::OffsetDateTime::now_utc() + time::Duration::days(days);
    let cert = params.self_signed(&key).unwrap();
    let tls = ServerConfig::builder_with_provider(default_provider().into())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], PrivateKeyDer::try_from(key.serialize_der()).unwrap())
        .unwrap();
    let (door, port) = door().await;
    let tls = TlsAcceptor::from(Arc::new(tls));
    tokio::spawn(async move {
        while let Ok((s, _)) = door.accept().await {
            if let Ok(s) = tls.accept(s).await {
                tokio::spawn(answer(s));
            }
        }
    });
    port
}

#[tokio::test]
async fn a_certificate() {
    let ask = |port: u16, own: bool| Ask { kind: "cert".into(), target: "127.0.0.1".into(), port, own, ..Ask::default() };
    let soon = secured("127.0.0.1", 5).await;
    let heard = reach::look(&ask(soon, true)).await;
    assert!(english(&heard).contains("runs out in 4 days"), "{}", english(&heard));
    assert_eq!(reach::days(heard.cert_ends.unwrap(), base::now()), 4);
    let long = secured("127.0.0.1", 200).await;
    let heard = reach::look(&ask(long, true)).await;
    assert!(heard.ok.is_ok() && heard.cert_ends.is_some(), "{}", english(&heard));
    assert!(english(&reach::look(&ask(long, false)).await).contains("not publicly trusted"));
    assert!(english(&reach::look(&ask(secured("other.example", 200).await, true)).await).contains("another name"));
    assert!(english(&reach::look(&ask(secured("127.0.0.1", -2).await, true)).await).contains("run out"));

    let web = Ask { kind: "web".into(), target: format!("https://127.0.0.1:{long}/"), own: true, ..Ask::default() };
    let heard = reach::look(&web).await;
    assert!(heard.ok.is_ok() && heard.cert_ends.is_some_and(|end| end > base::now() + 190 * DAY), "{}", english(&heard));
}

#[test]
fn down_only_after_two_failures_and_the_end_is_told_once() {
    let db = db::for_test(&[MODULE]);
    db.execute("INSERT INTO probe_check(name,kind,target,port,made_by,made_at) VALUES('Mail','port','192.0.2.25',25,'x',0)", params![]).unwrap();
    let heard = |ok: bool| Heard { ok: if ok { Ok(()) } else { Err(reach::why("không", "no")) }, ms: 5, cert_ends: None };
    let events = |db: &Connection| {
        let mut ask = db.prepare("SELECT kind,data FROM base_event ORDER BY id").unwrap();
        let all = ask.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        all.collect::<Result<Vec<(String, String)>, _>>().unwrap()
    };
    store(&db, 1_000, 1, 0, &heard(true)).unwrap();
    store(&db, 2_000, 1, 0, &heard(false)).unwrap();
    assert!(events(&db).is_empty());
    store(&db, 3_000, 1, 0, &heard(false)).unwrap();
    store(&db, 4_000, 1, 0, &heard(false)).unwrap();
    let all = events(&db);
    assert!(all.len() == 1 && all[0].0 == "fault.began" && all[0].1.contains("\"began\":2000") && all[0].1.contains("Mail: no"), "{all:?}");
    // An answer to a question that was changed meanwhile is dropped.
    store(&db, 5_000, 1, 9, &heard(true)).unwrap();
    assert_eq!(events(&db).len(), 1);
    store(&db, 6_000, 1, 0, &heard(true)).unwrap();
    forget(&db, 7_000, 1).unwrap();
    let all = events(&db);
    assert!(all.len() == 2 && all[1].0 == "fault.ended" && all[1].1.contains("\"back\":1"), "{all:?}");
}

fn visit<T>(db: &Connection, id: Option<i64>, sent: &[(&str, &str)], run: impl FnOnce(&Visit) -> T) -> T {
    let sent = Fields(sent.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect());
    let who = Who { name: "admin".into(), role: Role::Admin, way: Way::Setup };
    run(&Visit {
        c: Ctx { db, now: 100_000, lang: Lang::En },
        who: &who,
        me: None,
        id,
        sent: &sent,
        found: &Ok(None),
        site: "",
        demo: base::demo::Demo::Off,
        modules: &[&MODULE],
        every: &[],
    })
}

fn act(db: &Connection, path: &str, sent: &[(&str, &str)]) -> base::Result<Done> {
    let act = MODULE.desk.as_ref().unwrap().acts.iter().find(|a| a.path == path).unwrap();
    visit(db, None, sent, act.run)
}

fn page(db: &Connection, path: &str, id: Option<i64>) -> String {
    let view = MODULE.desk.as_ref().unwrap().views.iter().find(|a| a.path == path).unwrap();
    let Answer::Page(p) = visit(db, id, &[], view.build).unwrap() else { panic!("no page {path}") };
    format!("{} {} {} {} {}", p.title, p.sub.text(), p.mark.text(), p.right.text(), p.body.text())
}

#[test]
fn a_check_is_added_shown_changed_and_removed() {
    let db = db::for_test(&[MODULE]);
    let desk = MODULE.desk.as_ref().unwrap();
    let typed = |name: &'static str, target: &'static str| [("id", "1"), ("name", name), ("kind", "web"), ("target", target), ("every", "60"), ("on", "1")];
    page(&db, "checks", None);
    page(&db, "new", None);
    for wrong in ["ftp://192.0.2.10/", "https://name:word@192.0.2.10/", "192.0.2.10", "http://169.254.1.1:8080/x", "https://[fe80::1]/", "http://0.0.0.0/"] {
        assert!(act(&db, "add", &typed("Intranet", wrong)).is_err(), "{wrong}");
    }
    act(&db, "add", &typed("Intranet", "https://192.0.2.10/")).unwrap();
    assert!(act(&db, "add", &typed("Intranet", "https://192.0.2.10/")).is_err(), "the name twice");
    assert!(page(&db, "checks", None).contains("Intranet"));
    store(&db, 90_000, 1, 0, &Heard { ok: Ok(()), ms: 12, cert_ends: Some(100_000 + 30 * DAY) }).unwrap();
    assert!(page(&db, "check", Some(1)).contains("192.0.2.10"));
    page(&db, "edit", Some(1));
    act(&db, "test", &[("id", "1")]).unwrap();
    act(&db, "save", &typed("Intranet page", "https://192.0.2.11/")).unwrap();
    assert!(page(&db, "checks", None).contains("Intranet page"));
    assert_eq!(visit(&db, None, &[], desk.todo.unwrap()).unwrap().len(), 0);
    visit(&db, None, &[], desk.facts.unwrap()).unwrap();
    act(&db, "remove", &[("id", "1")]).unwrap();
    let left: i64 = db
        .query_row("SELECT (SELECT COUNT(*) FROM probe_check)+(SELECT COUNT(*) FROM probe_state)+(SELECT COUNT(*) FROM probe_hour)", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn its_words_reach_the_incident_and_the_message() {
    let modules = [incidents::MODULE, alert::MODULE, MODULE];
    let mut db = db::for_test(&modules);
    db.execute_batch(
        "INSERT INTO base_site(id,name) VALUES(1,'Site');
         INSERT INTO alert_way(kind,name,lang,shown,config,only_major,names,since,sites) VALUES('webhook','w','en','',x'00',0,1,0,'[1]');
         INSERT INTO probe_check(name,kind,target,port,made_by,made_at) VALUES('Mail','port','192.0.2.25',25,'x',0);",
    )
    .unwrap();
    let run = |db: &mut Connection, now: i64| {
        for job in modules[..2].iter().flat_map(|m| m.jobs).filter(|j| ["incidents.read", "alert.read"].contains(&j.name)) {
            let Work::Short(work) = job.work else { panic!("{}", job.name) };
            work(db, now).unwrap();
        }
    };
    let failed = Heard { ok: Err(reach::why("không mở được", "port closed")), ms: 5, cert_ends: None };
    store(&db, MINUTE, 1, 0, &failed).unwrap();
    store(&db, 2 * MINUTE, 1, 0, &failed).unwrap();
    run(&mut db, 10 * MINUTE);
    let view = incidents::MODULE.desk.as_ref().unwrap().views.iter().find(|a| a.path == "case").unwrap();
    let story = |db: &Connection| {
        let Answer::Page(p) = visit(db, Some(1), &[], view.build).unwrap() else { panic!("no incident") };
        format!("{} {}", p.title, p.body.text())
    };
    let shown = story(&db);
    assert!(shown.contains("Mail: port closed") && shown.contains("The software found a fault"), "{shown}");
    store(&db, 20 * MINUTE, 1, 0, &Heard { ok: Ok(()), ms: 5, cert_ends: None }).unwrap();
    run(&mut db, 21 * MINUTE);
    assert!(story(&db).contains("The fault is gone"));
    let mut ask = db.prepare("SELECT subject||' / '||body FROM alert_message ORDER BY id").unwrap();
    let sent = ask.query_map([], |r| r.get::<_, String>(0)).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
    assert!(sent.len() == 2 && sent[0].starts_with("Mail: port closed") && sent[0].contains("It began at"), "{sent:?}");
    assert!(sent[1].starts_with("The fault is gone: Mail"), "{sent:?}");
}
