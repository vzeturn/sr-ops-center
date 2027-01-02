# Use test of the map and the plan editor, version 1.2701.3

Every function was used once in Chromium and in Firefox on 2027-01-01, by a program that works the mouse and the keyboard as a person does.
Nothing here was tried on a real device of a customer. Devices were made up.

## How it was tried

1. The pages, scripts and rules of the real program, with a small stand-in for the data of the plan so that each check starts from the same plan: the 148 checks of the list below. 147 work in both browsers, 1 is open.
2. The real program with its own database, where saving, rights and two users matter: the list "With the real server".

## With the real server

| What was done | Chromium | Firefox |
|---|---|---|
| Take in a list (CSV), register a virtual machine, change a device | works | works |
| Draw a building, put a rack on the floor and a server into the rack; reload keeps the draft | works | works |
| Floor picture uploaded, publish, delete and undo, delete and publish, an older version back | works | works |
| Two windows change the same draft: the second is told, nothing is written over | works | works |
| Network lost while saving and while publishing, server restarted in between | works | works |
| List of 500 devices, one address taken by somebody else meanwhile: 499 saved, the one is named, "Try again" saves it | works, 4 s | works, 5 s |
| List of 500 lines with each address twice: "Look first" says which lines are left out | works | works |
| More than 40 buildings are refused when drawn, not when saved | works | works |
| Data of 1.2701.2 opened by 1.2701.3, the older program on its copy, then the new one again | works | not tried |
| Two different persons at the same time | not tried | not tried |

## Faults found by this test and repaired

- After somebody else had published, one's own plan could never be published again.
- A list of 500 devices froze the editor, and ticks were lost while it was saved.
- One device refused by the server stopped the saving of all behind it. Now the refused one is named with the reason and the others are saved.
- The list did not say before adding that an address is used twice. Now "Look first" says it per line.
- After a lost network the work was sent again only at the next change. Now it is sent again by itself, and closing the page warns while something is unsaved.
- The page for auditors said that no name is shown on a TV. Names are shown on the map if that set of pages is chosen; the page now says so and counts such TVs.
- The card of a fault on the TV could push "Nobody has taken it yet" off the screen.
- The trend of a device left out the last two hours.

## Open

- A machine may stand up to 0.3 m over the outer wall when it is dragged far outside. In Firefox the test tool sends no release of the mouse outside the window, so this is not proven there.
- Two people who change the same device at the same time: the last one wins, without a question. The drawing itself does ask.
- Saving or dropping a draft is not in the log of actions; publishing is.
- A device added a moment ago shows "not monitored" until the first measurement.
- Floor pictures are not shown on the TV.

## Not tried

- Real switches, printers, UPS and NAS: only simulators.
- Touch screens, screen readers, Safari.
- Memory and speed over a whole day.
- Two different people signed in at once in the browser; two windows of one account were, and two people are covered by a test of the server.

## The list

| Function | How | Chromium | Firefox |
|---|---|---|---|
| open editor on first floor | load page | works | works |
| breadcrumb Site, tree building, tree floor | clicks | works | works |
| tree fold / unfold building | click arrow twice | works | works |
| double-click building opens floors | mouse on site | works | works |
| Add building dialog (layout both, 3 floors) | button, fill, submit | works | works |
| Site tool Building: drag draws a building | B, drag | works | works |
| drag a building | mouse | works | works |
| resize building by handle | click, drag corner | works | works |
| pan site (hand tool) | H, drag empty | works | works |
| building properties: name, short, position, size | type in panel, Tab | works | works |
| duplicate building | select, button | works | works |
| delete building that holds devices | select, Delete button, confirm | works | works |
| add floor above / below | tree buttons | works | works |
| floor name, short, building size | panel | works | works |
| duplicate floor | panel button | works | works |
| move floor up / down | panel buttons | works | works |
| delete floor that holds devices (incl. racks) | panel button, confirm, undo | works | works |
| tool room: drag draws | pick tool, drag, Ctrl+Z | works | works |
| tool wall: drag draws | pick tool, drag, Ctrl+Z | works | works |
| tool machine: drag draws | pick tool, drag, Ctrl+Z | works | works |
| tool production line: drag draws | pick tool, drag, Ctrl+Z | works | works |
| tool shelf: drag draws | pick tool, drag, Ctrl+Z | works | works |
| tool desk: drag draws | pick tool, drag, Ctrl+Z | works | works |
| tool stairs: drag draws | pick tool, drag, Ctrl+Z | works | works |
| tool lift: drag draws | pick tool, drag, Ctrl+Z | works | works |
| tool machine: click without drag places default size | click | works | works |
| tool door: click on a wall | D, click room edge | works | works |
| door: swing / flip | select door, button | works | works |
| tool label: click, type text | T, click, dialog | works | works |
| tool polygon room: corners, Enter | P, 4 clicks, Enter | works | works |
| polygon: close by clicking first corner | clicks | works | works |
| polygon: finish by double-click | clicks, dblclick | works | works |
| polygon: drag a corner | select, drag point | works | works |
| click selects, drag moves a thing | mouse | works | works |
| resize a thing by handle | select, drag handle | works | works |
| thing properties: text, position, size | panel | works | works |
| room properties: name, kind | click room, panel | works | works |
| shift-click multi-select, align left/right/front/back | shift-click, buttons | works | works |
| click a thing, then at once drag it | click, drag within 0.4 s | works | works |
| message after a delete does not cover the toolbar | delete building, look | works | works |
| box select by dragging from empty floor | drag | works | works |
| Ctrl+A select all on floor | key | works | works |
| Ctrl+C / Ctrl+V | select, keys, paste twice | works | works |
| duplicate: Ctrl+D and button | key, button | works | works |
| turn: Q and button | key, button | works | works |
| delete: Delete key, Backspace, button | select, key | works | works |
| arrow keys move 0.5 m, Shift 5 m | keys | works | works |
| tool letter keys V H R P W D M N S K E I T | press each | works | works |
| zoom buttons, wheel, keys + - 0, shift-wheel | clicks, wheel | works | works |
| pan: space+drag, middle button, hand tool | mouse | works | works |
| tip box: close, stays closed | click, reload | works | works |
| building outline and rectangle outline | panel buttons | works | works |
| floor picture: load, calibrate, move, remove | file input, 2 clicks, dialog | works | works |
| floor picture: a file that is not an image | file input | works | works |
| device list: open, close button, Escape, #devices address | clicks, key | works | works |
| list: search | type | works | works |
| list: type filter, place filter | selects | works | works |
| list: sort by every column, both directions | click headers | works | works |
| list: tick rows, tick all, untick, count | checkboxes | works | works |
| list: ticks stay when "tick all" is used under a filter | tick 2, filter, tick all, clear filter | works | works |
| list: bulk delete + undo | tick 3, Delete, confirm, Undo | works | works |
| list open: Ctrl+Z undoes | delete one, press Ctrl+Z | works | works |
| list: bulk take off the map | tick placed rows | works | works |
| list: bulk place, then click on floor | tick, Place, click | works | works |
| list row: place, show, edit, delete | row buttons | works | works |
| new device dialog: Vietnamese, quotes, html in name, all fields | fill, Save | works | works |
| device dialog: empty name, no type, spaces only | Save | works | works |
| device dialog: a name already used (other case) | Save | works | works |
| device dialog: letters, negative, 0, huge in number fields | type, Save | works | works |
| device dialog: 300 characters | type | works | works |
| device dialog: double-click on Save | dblclick | works | works |
| edit a device and delete it from the dialog | edit, Save, Delete | works | works |
| device dialog: Enter saves, Cancel cancels | keyboard | works | works |
| dialog keeps keyboard focus (Tab 40 times) | keyboard | works | works |
| side panel: search and type chips | type, click chip | works | works |
| side panel: click a device, click a place | two clicks | works | works |
| side panel: click a placed device to jump | search, click | works | works |
| drag a device from the list onto the floor | mouse drag | works | works |
| drag a server from the list onto a rack symbol | mouse drag | works | works |
| drag from list, release on the top bar / outside the window | mouse drag | works | works |
| Escape in the middle of a drag from the list | mouse + Escape | works | works |
| drag a placed device back onto the list (take off) | mouse drag | works | works |
| drag a device on the floor; off the building | mouse drag | works | works |
| device selected: Move to, Take off, Settings | panel buttons | works | works |
| double-click a device opens its settings | dblclick | works | works |
| rack view: open by double-click, tree, back | clicks | works | works |
| rack view: second rack beside, close it | select, X | works | works |
| rack: drag a block to a free unit, onto a taken unit | mouse | works | works |
| rack: drag a block further than the screen shows (rack scrolls by itself) | wheel to the top, drag to the lower edge and hold | works | works |
| rack: arrow up/down moves a block one unit | focus, keys | works | works |
| rack: drag a server from the list into a unit; click-then-click | mouse | works | works |
| rack block: unit, side, Take off; units of the rack; front direction | panel | works | works |
| delete a rack that holds devices, undo | list Delete | works | works |
| CSV: paste, Look first, Add (BOM, CRLF, Vietnamese, ; separator, quotes) | paste, 2 clicks | works | works |
| CSV: tab separated (pasted from Excel) | paste | works | works |
| CSV: choose a file | file input | works | works |
| CSV: empty, no header, wrong separator | paste, Look first | works | works |
| CSV: duplicate names and 1 broken line among good ones | paste | works | works |
| CSV: wrong values (every abc, height -3, units 1000, port x, critical "no") | paste, Add | works | works |
| CSV: double-click on "Look first" must only preview | dblclick | works | works |
| CSV: change the text after Look first, then Add | preview, retype, click | works | works |
| CSV: file over 500 KB | file input | works | works |
| publish: draft label, dialog, ops shows it | move, Publish | works | works |
| publish: double-click | dblclick | works | works |
| undo / redo after publish | publish, Ctrl+Z | works | works |
| undo and redo: buttons, Ctrl+Z, Ctrl+Shift+Z, Ctrl+Y | keys, clicks | works | works |
| 60 changes, 60 undo, 60 redo | arrow keys | works | works |
| reload in the middle of a draft | move, F5 | works | works |
| Throw draft away | button, confirm | works | works |
| versions: list, Bring back, publish | two publishes, button | works | works |
| versions after 10 publishes (8 kept): the first plan can be brought back | 10 publishes | works | works |
| no buildings: start screen, each layout choice | delete both, click | works | works |
| Add building dialog: empty, spaces, letters, negative, 0, huge values, long name | Save each | works | works |
| Add building: double-click on submit | dblclick | works | works |
| label dialog: empty, spaces, 300 characters, double submit | fill, submit | works | works |
| building properties: empty name, width -5 / 0 / 2 / 100000 | panel | works | works |
| floor properties: empty name / short, building width -1 | panel | works | works |
| thing / room properties: empty room name, size 0 / -1 / huge, position -9999, empty number | panel | works | works |
| Escape in the middle of moving a thing | drag + Escape | works | works |
| Escape in the middle of a resize | handle drag + Escape | works | works |
| Escape in the middle of drawing a room | drag + Escape | works | works |
| move a thing, release outside the window | drag beyond edge | open | not provable |
| draw a room far outside the building | drag past the edge | works | works |
| make the building smaller than what stands on it | floor panel width 10 | works | works |
| two slow presses on a thing (0.3 s) and on Add floor | clicks | works | works |
| keyboard only: reach Device list, New device, save; place in floor | Tab, Enter | works | works |
| keyboard only: select something on the drawing | Tab to canvas, keys | works | works |
| browser Back after going Map -> Edit -> floor -> device list | Back button | works | works |
| two tabs with different drafts, publish in both | second tab, publish, publish | works | works |
| two tabs edit the draft in turn, reload: all changes kept | edit A, edit B, edit A, reload | works | works |
| window 1366x768: every control reachable (floor, site, list, dialog) | measure + picture | works | works |
| window 1366x768: every control reachable | measure + picture | works | works |
| window 1280x720: every control reachable (floor, site, list, dialog) | measure + picture | works | works |
| window 1280x720: every control reachable | measure + picture | works | works |
| window 1000x700: every control reachable (floor, site, list, dialog) | measure + picture | works | works |
| window 1000x700: every control reachable | measure + picture | works | works |
| window 390x844: every control reachable (floor, site, list, dialog) | measure + picture | works | works |
| window 390x844: every control reachable | measure + picture | works | works |
| window 3840x2160: every control reachable (floor, site, list, dialog) | measure + picture | works | works |
| window 3840x2160: every control reachable | measure + picture | works | works |
| 500 devices by CSV, then search, sort, drag, draw (times) | paste, clicks | works | works |
| floor with 300 devices: place all, move, zoom (times) | list bulk place, drag | works | works |
| message: close button | delete a building, press x | works | works |
| CSV: "choose a CSV file" (BOM + CRLF + Vietnamese) | file chooser | works | works |
| new device dialog: change of type changes the fields | select | works | works |
| rack: "Front door faces" | select rack, props, choose Left | works | works |
| rack editor: click a block and the rack name | double click rack, click | works | works |
| server properties: move a virtual machine to another host | select host | works | works |

# Use test of all other pages, version 1.2701.4

Every function was used once in Chromium and in Firefox on 2027-01-01 with the built program and its own database on a Mac, signed in with the emergency key. UniFi, MikroTik and SNMP devices, the mail server and the receiver of webhooks were simulators.
| Function | Chromium | Firefox |
|---|---|---|
| Device: add, change, refuse a name in use, put behind another, out and back | works | works |
| Device: pause and watch again, maintenance now | works | works |
| Maintenance: planned daily, called off, refused when it ends before it begins | works | works |
| Device list from CSV | works | works |
| Look for devices: start, stop, take in what was ticked | works | works, without taking in (nothing new was left) |
| Check of a web page: add, test now, change, remove | works | works |
| Alert by webhook: add with a test message, test again, refuse a wrong time, off, on, remove | works | works |
| Alert by mail through a mail server: add, the test message arrives, remove | works | works |
| Incident by hand: open, take, give to somebody, level with its reason, note, pass on, solution, end | works | works |
| Incident of a fault: take | works | works |
| Risk: enter, action, control, proposal, decision | works | works |
| Risk register to Excel, changed there, looked at, taken in; a file that is no workbook is refused | works | works |
| UniFi and MikroTik: certificate shown and confirmed, wrong account told, right account, devices and their readings, rename without typing the account again, another address asks for it again, off, on, remove | works | works |
| SNMP 2c: save, read, remove | works | works |
| Cables found by switches: shown on the map, devices connected by them with one click | works | not tried |
| TV address: make and close | works | works |
| Rights: an unknown Windows name is refused | works | works |
| Emergency key: make a new one, a wrong proof is refused, the new one opens, the old one no longer | not tried | works |
| Settings: change and back, logo in and out, refuse a file that is no picture, a module off and on | works | works |
| Demo data off and on | not tried | works |
| Log of actions shows who did it | works | works |
| 1.2701.5: runs out next, its CSV, graphs of a device for day, week, month, year, on 390 px | works | works |
| 1.2701.5: messages of devices over UDP and TCP, filters, a sender in no list is not kept | works | works |
| 1.2701.5: ten failed sign-ins open one incident; a rule off and its number changed | works | works |
| 1.2701.5: new devices: a public range is refused, a private one is looked through | works | works |
| 1.2701.5: a new device registered, another left as known | works | not tried (nothing new was left) |
| 1.2701.5: every page opened once (115 pages of 65 kinds): no error, none too wide, all English | not tried | works |

## Faults found by this test and repaired

- Looking for devices refused a single address (a.b.c.5). It is accepted from 1.2701.5.
- The filters of Device messages showed everything, because the first page of a part did not get what was asked for in its address (1.2701.5).
- Settings that are on or off had to be typed; they are a choice now (1.2701.5).
- The story of every fault said that a check of a service failed, also for a message of a device (1.2701.5).

## Open

- A check of an address on the own machine is accepted and only says later that it may not be checked.
- Giving a role to a real Windows name and finishing the setup need Windows; the installer test on Windows Server covers the setup, not this walk.

## Not tried

- Messages by Telegram and Teams, tickets in ServiceNow, Omada, Aruba and SNMP 3 in this walk; their tests use recorded answers.
- Real devices.
