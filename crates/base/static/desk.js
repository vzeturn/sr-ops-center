// The working pages work without this file. It keeps what was typed when something is refused, and opens the menu on a phone.
"use strict";
(() => {
  const menu = document.querySelector(".menu"), nav = document.getElementById("menu");
  if (menu) menu.onclick = () => menu.setAttribute("aria-expanded", String(nav.classList.toggle("open")));

  // A file is read here and put into the text field, so that a person sees what is sent.
  document.addEventListener("change", e => {
    if (!e.target.dataset.all) return;
    for (const one of e.target.form.querySelectorAll('input[type="checkbox"]')) if (one.name === e.target.dataset.all) one.checked = e.target.checked;
  });

  document.addEventListener("change", async e => {
    const into = e.target.type === "file" && document.getElementById(e.target.dataset.into);
    const file = into && e.target.files[0];
    if (!file) return;
    if (e.target.dataset.as !== "bytes") { into.value = await file.text(); return; }
    const all = new Uint8Array(await file.arrayBuffer());
    let text = "";
    for (let i = 0; i < all.length; i += 32768) text += String.fromCharCode(...all.subarray(i, i + 32768));
    into.value = btoa(text);
  });

  document.addEventListener("submit", async e => {
    const form = e.target;
    if (form.method !== "post") return;
    e.preventDefault();
    if (form.dataset.ask && !confirm(form.dataset.ask)) return;
    const buttons = form.querySelectorAll("button");
    const free = on => buttons.forEach(b => { b.disabled = !on; });
    const say = text => {
      let p = form.querySelector(".refused");
      if (!p) { p = document.createElement("p"); p.className = "banner refused"; p.setAttribute("role", "alert"); form.prepend(p); }
      p.textContent = text;
      p.scrollIntoView({ block: "nearest" });
    };
    const body = new URLSearchParams(new FormData(form, e.submitter));
    free(false);
    try {
      const r = await fetch(form.action, { method: "POST", body, headers: { "x-desk": "1" } });
      const a = await r.json();
      if (a.go) {
        // The same page again must be loaded anew, also when only the part after # differs.
        if (new URL(a.go, location.href).pathname === location.pathname) location.reload(); else location.href = a.go;
        return;
      }
      if (a.page) {
        const main = document.getElementById("main") || document.body;
        main.innerHTML = a.page;
        main.focus();
        return;
      }
      say(a.refused);
    } catch {
      say(document.documentElement.lang === "en" ? "The server does not answer. Nothing was changed for certain; look before you try again." : "Máy chủ không trả lời. Chưa chắc thay đổi đã được lưu, hãy xem lại trước khi làm lại.");
    }
    free(true);
  });
})();
