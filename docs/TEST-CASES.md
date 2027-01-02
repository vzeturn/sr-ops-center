# Test cases of release 1

Written before the code. The name in square brackets is the test that holds the case; a case without a test is open.

## Monitoring
1. One lost answer changes nothing. Three in a row are a loss that began with the first of them; two good answers in a row end it at the first of them. [monitor: one_or_two_lost_answers_change_nothing; three_lost_answers_are_a_loss_from_the_first_of_them; it_is_back_from_the_first_of_two_good_answers]
2. A device that was never measured is "waiting": not green, not counted as responding. [monitor: a_device_that_never_answered_is_waiting_and_not_lost]
3. Maintenance: a loss opens no fault. If the device is still silent when maintenance ends, the fault begins at that moment. [monitor: maintenance_opens_no_fault_and_its_end_does]
4. A whole area without an entered order is one fault. A device and those behind it are one fault. Two areas are two faults. Everything silent at once says that the server itself may have lost its network. [monitor: a_whole_area_without_an_order_is_one_fault; a_device_and_those_behind_it_are_one_fault; everything_silent_is_one_fault]
5. A device that joins within 15 minutes belongs to the same fault; two faults that turn out to be one are joined; the fault ends with its last device. [monitor: later_devices_join_and_two_faults_become_one]
6. The service restarts during a fault: it is the same fault afterwards, with the first start time. [monitor: a_restart_during_a_fault_keeps_the_fault]
7. The service stood still for an hour: that hour counts neither as reachable nor as lost. [monitor: availability_equals_the_calculation_by_hand]
8. Slow: only after five minutes above the usual value, only with enough history, and never because of one ordinary device. [monitor: slow_only_after_five_minutes_above_the_usual_value; without_history_nothing_is_slow]
9. Availability equals a calculation by hand, over a gap, a maintenance and an open loss. [monitor: availability_equals_the_calculation_by_hand]
10. A device is deleted, moved or gets another address while it is silent: nothing stays open for ever. [monitor: a_removed_or_changed_device_leaves_nothing_open]
11. An order that closes a circle is refused, and harmless if it is in the data. [base: a_circle_is_refused_and_harmless_in_the_data]

## Wall pages
12. No address or account of a device leaves the server on a TV address, in any state; names only on the page "Map", not on "Map without the names of devices". [web: no_name_or_address_of_a_device_leaves_the_server_in_any_state]
13. A withdrawn address is closed at the next request and says the same as an address that never existed. [web: a_withdrawn_address_says_the_same_as_one_that_never_existed]
14. A TV address opens nothing else, and takes no writing request. [web: an_address_opens_nothing_else_and_takes_no_writing_request]
15. Only the internal network gets an answer. The forwarded address counts only when it comes from IIS with the pairing secret, and only when it is the only header of its name. [web: only_the_internal_network_and_only_through_iis]
16. A withdrawn screen is told so at once, also while 300 others ask for wrong addresses; withdrawn and unknown take the same time, and a real screen is not slowed down. [web: a_withdrawn_screen_hears_it_at_once_while_others_ask_for_wrong_addresses]
17. Data older than three rounds is grey on every page; nothing stays green, yellow or red.
18. No device yet, and devices without a result, are two different sentences. [web: nothing_entered_and_nothing_measured_are_two_sentences]
19. Five buildings: split in pages of three, the one in trouble first. Long names, areas with more than 16 devices. [web: five_buildings_make_two_pages_and_all_numbers_agree]
20. All pages speak from the same moment: their numbers agree. [web: five_buildings_make_two_pages_and_all_numbers_agree]
21. Connections: only what was entered is drawn, and the page says so where nothing was entered.
22. A name with HTML in it stays text.
23. The clock of the TV is wrong: times and the age of the data are right.
24. Network away and back, server restarted, product updated: the page comes back by itself.
25. 24 hours without reload: memory stable, no missed update.
39. Somebody else who writes to the database does not stop the screens. [web: somebody_else_who_writes_does_not_stop_the_screens]
40. A job that feeds the wall has not run although the service is alive: the pages of its module say that they are not working, and "today" is yellow. The reason stays on the server. [web: a_module_that_does_not_keep_up_is_never_good_news]
41. A device that is left out while the others are measured is "waiting". [web: a_device_that_is_left_out_is_not_shown_as_well]
42. "Today" names the first reason of every module before a second one of any. [base: today_names_the_first_reason_of_every_module_before_any_second_one]
43. The clock of the server is set back: every device is asked again at once, no loss stays unseen, data dated in the future is not "just updated", and a fault that nobody has ended is never "no faults". [monitor: a_clock_that_is_set_back_hides_no_loss; web: neither_a_missing_measurement_nor_a_wrong_clock_makes_a_fault_look_good]
44. The browser shows data from the future as old. The store of the browser is full: the page works without it. Both open: they need a browser.

## Modules
26. A third tiny module is added without a change in the base. [base: tests/modules.rs, module "tiny"]
27. A module that fails loses its own page only; the others stand and the failure is named. [base: a_failing_module_loses_its_own_pages_only_and_the_fault_is_named; jobs_run_beside_a_failing_one_and_rest_while_their_module_is_off]
28. A module switched off has no page and no job; its data is still there when it comes back. [base: a_module_that_is_off_has_no_page_and_keeps_its_data]

## Incidents
29. An incident follows its fault: opened once, raised, ended at the time of the fault. An event of an unknown fault changes nothing. [incidents: an_incident_follows_its_fault; events_of_an_unknown_fault_change_nothing]
30. Faults that turn out to be one count once and keep what people did. [incidents: faults_that_turn_out_to_be_one_count_once_and_keep_what_people_did]
31. Yellow only after the limit of the severity; limits that cannot be read fall back to the usual ones. [incidents: yellow_only_after_the_limit_of_its_severity]
32. A day is 24 full hours; the day before is counted without overlap. [incidents: the_day_is_counted_from_now_and_fills_every_hour_once]
33. The first person who takes an incident stays; each step is in the audit log. [incidents: steps_show_what_is_missing]

## Risks
34. An empty register is not green. [risk: an_empty_register_says_so_and_is_not_green]
35. Levels follow the settings. [risk: levels_follow_the_settings]
36. Yellow only by an overdue action or review, a critical risk or an undecided proposal; due today is not overdue. [risk: yellow_only_by_facts_that_are_counted]
37. A closed risk takes its actions, reviews, controls and proposals out of the counts. [risk: a_closed_risk_takes_its_actions_reviews_and_controls_with_it]
38. The three pages of the register show the same numbers. [risk: the_pages_of_the_register_agree]

## Sign-in and roles
45. Without a role nothing of the working pages is seen: no name, no count, no menu; a call is refused at the server too. A TV address opens no working page.
46. A role comes from a Windows group or a single account, by its SID and not by its name. The highest role counts. A role that was taken back ends with the next click.
47. Reader sees, operator works, administrator arranges. Every page and every call is tried with every role; one that names no role does not build.
48. Before "Finish the setup" the setup code of the server or an administrator of the server opens everything; afterwards the code is dead. A new code replaces the old one, a code older than seven days is dead.
49. "Finish the setup" needs an administrator from Windows and an emergency key that was typed back. What is missing is named.
50. The last administrator cannot be removed, and nobody can take the role from himself by accident. On the server a new emergency key can always be made; the old one and its open sessions end at once.
51. The emergency key is made by the product, shown once, stored only as a digest. Each use, each refusal is in the audit log; refusals fill it with one line a minute at most.
52. A session of the emergency key ends after 30 minutes without use and after 8 hours. Its cookie cannot be read by a script and is not sent from other sites.
53. A forged user header, two of them, or one without IIS gives no role. The handle is always closed.
54. A form that another site sends is refused, also without an Origin header.
55. A name with HTML in it stays text on every working page.
56. The audit log says who, what, on what and when, for every change; it cannot be changed. No key and no address of a TV is in it.

148. A new emergency key takes the place of the old one only when it was typed back: a sheet that nobody wrote down locks nobody out. Only the newest one counts. A key from the console of the server holds at once. [base: the_old_emergency_key_holds_until_the_new_one_is_typed_back]

## Devices
57. A device is added, changed, moved, taken out, taken back. Its history stays. Two people change it at the same time: the second one is told and nothing is lost.
58. Behind: a circle is refused in the form and in the import. A device that others stand behind can be taken out; the others then stand alone and the page says how many.
59. A list from Excel or CSV: with comma, semicolon or tab, with and without quotes, with BOM, Vietnamese or English headings, in any order of columns. First only a look: how many are new, changed, the same, refused, each refused line with its reason.
60. The import is all or nothing, and gives the same numbers as the look. The same list again changes nothing.
61. A copy of Uptime Kuma (JSON): devices with ping, port and web page, groups as areas, a paused one is not added without a word. What cannot be taken over is counted and named.
62. Planned maintenance: from, until; over by itself.
63. 500 devices: the list, the search and the import stay quick. More than 5,000 lines are refused before anything is changed, from Excel and from Uptime Kuma. [base: a_list_that_is_too_long_or_not_utf_8_is_refused]
66. Two rows with one address, where one device with that address is known: the first renames it, the second is a new device. The look says the same. [base: one_device_never_stands_for_two_rows]
67. A list that is not UTF-8 is refused with the way to save it. [base: a_list_that_is_too_long_or_not_utf_8_is_refused]
68. The data of the first version is brought up to date and has the same shape as new data. A released step is never changed. [base: data_of_the_first_version_is_brought_up_to_date]
69. While Windows looks for an account over a slow network, everybody else works on; only an administrator makes it look. [web: a_slow_look_at_the_accounts_holds_up_nobody]

## TV screens in the working pages
64. A screen is made with name, language, pages and seconds; its address is shown once. Withdrawn: closed at once.
65. Only an administrator sees or changes screens.

## Working pages of monitoring and incidents
70. The availability of a month: only measured minutes count, planned maintenance does not. The time before the first own measurement comes from the older program. [monitor: availability_equals_the_calculation_by_hand; the_time_without_connection_is_the_one_the_old_program_reports]
71. An incident from the fault to the solution: taken, passed on, noted, closed; who and when stay. [web: an_incident_from_the_fault_to_the_solution]
72. An incident that a person opens and closes, without a fault. [web: an_incident_that_a_person_opens_and_closes]

## Map of the network
136. Every device is on the page exactly once: in the tree below the one in front of it, or with its area when nothing stands in front of or behind it. [web: the_map_shows_every_device_once_and_where_a_loss_begins]
137. A lost device behind a lost one says so and does not count as the beginning; the branch with the fault is open. [web: the_map_shows_every_device_once_and_where_a_loss_begins]
138. One building shows its devices and those in front of them, also from another building. [web: the_map_of_one_building_keeps_what_stands_in_front]
139. A row of 3,000 devices, each behind the other, and a circle in the data: the page comes and nothing is missing. [web: a_strange_map_does_no_harm]

## Trends
140. The last 24 hours, 7 or 30 days against the same time before it: connected, faults, average until it is back, one fault every so often. No data before says so and is no zero. [web: trends_show_the_loss_and_what_was_before]
141. The line of the answer time is broken where nothing was measured. [monitor: a_line_breaks_where_nothing_was_measured]
142. A fault that is not over does not count into the average. [monitor: the_average_leaves_out_what_is_not_over]
143. Incidents by month: an open one within its limit is neither in time nor late; joined ones count once. [web: months_of_incidents_and_risks]
144. Risks by month: new, closed, open at the end of the month, also for a risk that was closed later. [web: months_of_incidents_and_risks]

## Page for auditors, name and logo
145. The page says who may do what, what leaves the server and what is kept, from the running installation. A reader sees the names of the ways to alert, only an administrator where they go. No password in it. [web: the_page_for_auditors_tells_the_truth]
146. The name of the organisation stands on every page and is text, also with < in it. [web: name_and_logo_of_the_organisation]
147. A logo is a PNG or SVG below 300 KB, known by its content. It is sent as a file, so that a script inside never runs. Only an administrator changes it; without one there is no picture. [base: a_logo_is_known_by_its_content; web: name_and_logo_of_the_organisation]

## Working pages of the risk register
73. A risk needs a name, an owner and four scores from 1 to 5. A code in use is refused, an empty one is given. [web: a_risk_with_its_actions_controls_and_a_proposal]
74. The level of today of a risk that is there moves only by a proposal, and somebody else decides; an administrator may do both. The form, a forged form and a workbook are held to the same. A new risk gets its first level from whoever adds it, so somebody who closes a risk and adds it again with a lower level is not stopped; both stand in the log and in the list of closed risks. [web: a_risk_with_its_actions_controls_and_a_proposal; a_workbook_is_looked_at_and_then_taken_in]
75. A decided proposal cannot be decided again. A closed risk takes no proposal. When the risk was closed or its level changed after a proposal, the proposal can only be refused. [web: a_risk_with_its_actions_controls_and_a_proposal]
76. A closed risk leaves the list, the actions and the overview, and is found again under "closed". [web: a_risk_with_its_actions_controls_and_a_proposal]
77. A workbook: first a look that leaves nothing behind; with one bad row nothing is taken in and the row is named; what the look counts is what is taken in. [web: a_workbook_is_looked_at_and_then_taken_in]
78. The workbooks of grc-dashboard can be read: its names of sheets, columns and states. [web: a_workbook_is_looked_at_and_then_taken_in]
79. A file that is no workbook, a cut one and one that unpacks to too much are refused; so is a small one that stands for much, before it takes the memory: two cells far apart, many sheets, one long text in many cells. [web: a_workbook_is_looked_at_and_then_taken_in; sheet: a_small_file_that_stands_for_much_is_refused_before_it_takes_the_memory]

## Data of the older programs
80. Taken over once: a second run takes nothing twice; the old file is only read, also while the old program has it open. [incidents: the_incidents_of_kuma_dash_are_taken_over_once; risk: the_register_of_grc_dashboard_is_taken_over_once]
81. For every kind: there, taken, known, left out with the reason; the sum fits. A look leaves nothing behind, no copy and no folder. A part whose table is missing in the file is named. [the same]
82. A number that both programs gave to different things never joins them: the old risk is left and named, and its actions and controls are left with it. [risk: a_number_that_is_used_here_never_joins_two_things]
83. What went on in the old program after the first run: an incident that is still open here is ended, everything else that differs is left and named. Nothing that was written here is replaced. [incidents: the_incidents_of_kuma_dash_are_taken_over_once; risk: a_number_that_is_used_here_never_joins_two_things]
84. A device with two old monitors, or in two old files: every moment counts once, the monitor that is still there counts from its beginning on. [monitor: a_device_with_two_old_monitors_is_counted_once_at_every_moment]
85. A file in use is copied from one moment, with the changes that stand beside it, or not at all. [base: a_copy_of_a_file_in_use_is_of_one_moment]

## Copies of the data
96. One copy a night, checked before it counts; those of 30 days are kept; files of others in the folder stay. After a night without power it is made at the first look. [base: one_copy_a_night_and_the_oldest_goes]
97. A second folder on another machine: when it cannot be reached, that is said on the overview, and it gets the copy as soon as it can. [base: the_second_folder_gets_it_as_soon_as_it_can]
98. Back to a copy while the web program has the data open; what was there is copied first. A damaged or strange file and one of a newer version change nothing. [base: back_to_a_copy_and_back_again]
110. A clock that was ahead and is put right: the next night has its copy, and the names from the future do not push out new ones. Many copies made by hand on one day push out no night. [base: a_clock_that_was_ahead_stops_no_copy, copies_by_hand_push_out_no_night]
111. Back to a copy when the data itself is damaged: the damaged files are kept as they are. If they cannot be kept, nothing is changed. The same when it cannot even be opened: the new data is made beside it first, and what an earlier way back kept is never written over. [base: back_from_damaged_data, back_from_data_that_cannot_even_be_opened; installer]

## Alerts
99. A fault is told once per way, after the wait; its end is told only to whom its beginning was told; a loss shorter than the wait disturbs nobody. [alert: a_fault_is_told_once_after_the_wait_and_so_is_its_end, a_short_loss_disturbs_nobody]
100. A fault that becomes major is told once more, and for the first time to whom only major ones matter. [alert: who_wants_only_major_faults_hears_when_one_becomes_major]
101. Two faults that become one are told as one, also when the older one began before this part was there. [alert: two_faults_that_become_one_are_told_as_one]
102. A new way, or one that was switched on again, hears nothing of what was before. [alert: a_new_way_does_not_hear_about_what_was_before]
103. Devices are named only if it was chosen for that way, ten at most. [alert: devices_are_named_only_if_it_was_chosen_and_not_without_end]
104. A server that does not answer holds up no other way; its messages wait in order, are tried again with growing pauses of at most 15 minutes, and are given up after a day. [alert: a_way_that_fails_is_tried_again_and_holds_up_no_other, many_messages_go_out_as_one_and_an_old_one_is_given_up]
105. More than three waiting messages go out as one. The list keeps 90 days. [alert: many_messages_go_out_as_one_and_an_old_one_is_given_up]
106. A password, a token and the address of a webhook are never shown again: not on a page, not in the log, not in an error. After a move to another server they are typed in again. [web: a_way_to_alert_keeps_its_secret; alert: a_failure_is_named_without_the_key, what_another_server_sealed_is_named_and_not_sent; base: what_is_sealed_can_be_read_here_and_not_when_it_was_changed]
107. A stored secret stays only while it goes to the same place: another mail server, account or webhook address asks for it again. [web: a_way_to_alert_keeps_its_secret]
108. No password and no token over a connection without encryption; a mail server that does not offer the encryption that was chosen gets nothing; a redirect is not followed. [alert: what_is_typed_in_is_looked_at, a_mail_without_the_promised_encryption_is_not_sent, a_failure_is_named_without_the_key]
109. Only an administrator sees and changes it. A way that cannot send stands on the overview with its reason. [web: a_way_to_alert_keeps_its_secret]
112. An old fault that grows or becomes major is told also to a way that was added after its beginning. [alert: a_new_way_hears_when_an_old_fault_grows]
113. A message goes out only when the try could be written down first; if the disk is full it is not repeated every few seconds. [alert: what_cannot_be_written_down_is_not_sent]
114. A clock that was ahead and is put right holds up no way and no message; a jump gives nothing up that was never tried. [alert: a_clock_that_was_ahead_holds_up_nothing, many_messages_go_out_as_one_and_an_old_one_is_given_up]
115. A mail address that the server refuses does not keep the mail from the others and is named; a wrong password is one refused sign-in, not one for each address. [alert: one_refused_address_does_not_keep_the_mail_from_the_others, a_message_that_only_some_got_is_not_sent_again]
125. An address that takes the mail only later, or did not get it because the server went away, gets it later on its own; the others neither wait nor get it twice. [alert: an_address_that_was_put_off_gets_it_later_and_holds_up_nobody, an_address_that_may_take_it_later_is_named]

## Tickets in ServiceNow
127. One fault is one ticket: when the answer to a new ticket is lost, the next try finds the ticket by its correlation_id and makes no second one. [alert: a_ticket_is_made_once_also_when_the_answer_is_lost]
128. A fault that becomes major raises impact and urgency of its ticket; the end writes a note or resolves it, as chosen; a ticket that a person closed stays as it is. [alert: a_ticket_follows_its_fault]
129. Of two faults that become one, the ticket of the second says so and is not left open behind; when only the second had one, the one fault goes on with it. [alert: two_faults_that_become_one_keep_one_ticket]
130. Tickets are never put together in one message, at most five messages go out in one round, and they go on their own: a slow ServiceNow holds up no mail. [alert: tickets_stay_apart_and_do_not_hold_up_the_mail]
131. "Only when somebody asks" makes no ticket by itself. The button makes one, also for an incident opened by hand; pressing it twice makes one. [alert: a_ticket_only_when_somebody_asks; web: an_incident_gets_a_ticket]
132. Number, state and assignee come back into the incident, and only a change is written down. A number that a person typed in stays. [alert: the_state_of_a_ticket_comes_back; web: an_incident_gets_a_ticket]
133. The test only reads. An answer that is not from ServiceNow, a ticket without the right correlation_id, a refused sign-in: each is an error with its reason and without password. [alert: what_servicenow_refuses_is_named_without_the_password]
149. The answer to a new ticket does not come, and ServiceNow makes it later: for three minutes it is only looked for, then it may be made again. The same when the service stopped while it asked, or the clock was ahead. It is only made again when the ticket before it came back with its correlation_id; otherwise a person is asked to look first. [alert: a_ticket_that_comes_late_is_not_made_twice, the_first_ticket_without_an_answer_is_not_made_twice]
150. ServiceNow does not keep the correlation_id and says nothing: the ticket is followed by its id, the missing right is named, no second one is made, not even after a lost answer. [alert: a_ticket_without_its_mark_is_followed_and_named, all_that_waits_for_a_ticket_goes_in_its_order]
151. One ticket that is refused holds up no other; a refused sign-in stops them all, and the question how the tickets are too, with longer and longer pauses: the account is not locked by us. [alert: a_ticket_that_is_refused_holds_up_no_other]
152. A way that was switched off and on again: its tickets hear of the end that came meanwhile, also one of which nobody knew yet whether it was made; nothing else is told later. [alert: a_ticket_hears_of_the_end_that_came_while_its_way_was_off]
153. A fault joins another before its number is known on the page: the one that goes on shows the number. [alert: a_joined_fault_gives_its_number_to_the_one_that_goes_on]
154. ServiceNow is removed: the number stays at the incident, and the tick to write into the ticket is gone. Nothing is written into a closed ticket, and that is said. [incidents: a_ticket_that_nobody_keeps_any_more_leaves_its_number; alert: all_that_waits_for_a_ticket_goes_in_its_order]
134. A note or a solution goes into the ticket only when the person left the tick on. [web: an_incident_gets_a_ticket]
135. Only https; one ServiceNow at most; another address or account asks for the password again. [alert: what_is_typed_in_is_looked_at; web: one_servicenow_at_most]

## Faults one after the other
116. A device that has been dead for longer than 15 minutes has no part in a fault of today: every large fault is a new one, is told, and ends by itself. [monitor: a_device_dead_for_days_has_no_part_in_the_fault_of_today]
117. Two minutes after the last device came back, the few that stay away are a fault of their own, and the large one is over: the TV is not red for days. Also when the service restarts in between. [monitor: what_stays_away_after_a_large_fault_is_a_fault_of_its_own]
122. A device that comes and goes inside a large fault belongs to it: nothing ends and begins again. The large fault goes on while more than half of it is away; a single later loss in that area is no large fault, but several that leave nothing standing are one. [monitor: several_that_leave_nothing_standing_are_a_large_fault_and_one_is_not, a_device_that_comes_and_goes_does_not_end_and_begin_a_large_fault]
123. An important device that stays away does not keep the fault of the whole network open; it is a large fault of its own, once and not again when the one behind it is back. [monitor: an_important_device_stays_one_fault_when_the_one_behind_it_is_back, a_large_fault_with_less_than_half_of_it_left_is_over_also_with_an_important_device]
124. When two faults become one, no device stays behind in the one that is gone, and its number is never given to another fault, so every fault has its incident. [monitor: a_fault_that_goes_into_another_one_leaves_no_part_behind]

## Ports and web pages
118. The address alone says how a device is asked; an account, a space, a line break, a ?, a # or a port that is none is refused, in the form, in a list and from Uptime Kuma. [base: the_address_says_how_a_device_is_asked; web: a_device_through_its_whole_life]
119. From Uptime Kuma a port comes with its number and a page with its path, without its sign-in and without what follows the question mark. One that is turned upside down is left out; one with a word or a code of its own comes as a simple page, and both are said. [base: a_copy_of_uptime_kuma_is_read]
120. A page is there when it answers, also when it sends elsewhere or wants a sign-in; an error from 404 on, an answer that is none and a silent one are not, and the reason is named. The words of the answer may be in any alphabet. [monitor: a_page_is_there_unless_it_reports_an_error, a_page_that_never_answers_is_given_up, a_page_that_talks_without_end_or_without_sense_gives_no_number]
121. A port takes a connection or refuses it; https on a page without encryption is named. [monitor: a_port_takes_a_connection_or_not, a_page_without_encryption_is_no_https_page; installer: also a certificate that nobody trusts]
126. All addresses of a name are asked until one answers, and a name that does not answer is looked up again; link-local addresses are never asked. An address this computer cannot use hides no other, and a slow page keeps its time. A name that waits for its turn to be looked up is not taken for one without an address. [monitor: a_name_that_waits_for_its_turn_is_not_a_name_without_an_address, every_address_of_a_name_is_asked_until_one_answers, an_address_this_computer_cannot_use_hides_no_other, a_slow_page_with_several_addresses_has_its_whole_time]

## What the two older dashboards could do and this one learned last
155. Maintenance is planned ahead for one or many devices, changed and called off. It reaches a device just before it begins and never shortens a maintenance that is on already. [web: maintenance_is_planned_changed_and_called_off; base: a_plan_reaches_its_devices_just_before_it_begins, a_plan_never_shortens_a_maintenance_that_is_on]
156. A paused device is not asked and opens no fault. The time of a pause or a maintenance is not measured, and a loss from before it does not count on. [web: a_device_can_be_paused_and_have_its_own_pace; monitor: time_in_maintenance_or_pause_is_not_measured, a_loss_before_a_pause_does_not_go_on_after_it]
157. A device with its own pace and patience is asked and judged by them, the others as before. [monitor: a_device_with_its_own_pace_and_patience]
158. What stands behind what is entered for a building in one table; a circle or an unknown name changes nothing. [web: the_order_of_a_building_is_entered_in_one_table]
159. Devices are filtered by building, area and kind; names that do not follow the pattern are listed. [web: the_list_of_devices_is_filtered_and_names_are_checked; base: a_name_is_compared_with_the_pattern]
160. An incident of nothing but kinds that matter less is of the lowest level. A major one never is, one that a person judged stays, and a device of another kind lifts it. [incidents: an_incident_of_minor_devices_only_is_of_the_lowest_level]
161. Limits that were entered for three levels go on to hold; the last pair is then for the fourth level too. [incidents: three_limits_of_before_still_hold_for_the_fourth_level]
162. An incident is handed to a named person, and again to another one; the time at which it was first taken stays. The list and the export show one month and one level. [web: an_incident_is_given_to_somebody_and_is_found_by_month_and_level]
163. A way to alert has its own wait and hears of every fault, of major ones or only of the loss of everything. [alert: a_way_can_wait_longer_and_hear_only_of_the_worst; web: a_way_to_alert_has_its_own_wait_and_buildings]
164. A way for some buildings hears of no other. It does hear when everything is lost, when a device is no longer known and when its buildings are gone: rather too much than nothing. [alert: a_way_for_some_buildings_hears_of_no_other]
165. The page of one device shows its losses and answer times. [web: the_page_of_one_device_shows_its_losses]
166. The map of risks before controls and of today, risks by NIST CSF function and level, and the search of actions and controls lead to the right risks. [web: a_risk_with_its_actions_controls_and_a_proposal]
167. The fourth level and the guessed end of kuma-dash are taken over. [incidents: the_incidents_of_kuma_dash_are_taken_over_once]
168. Two maintenance plans for one device: ending one early leaves the other one on, and a time announced at the device stays. [base: a_plan_that_ends_early_leaves_the_others_on, a_plan_and_a_time_announced_at_the_device_live_side_by_side]
169. A dead device that is paused, taken out, given another address or put into maintenance ends its fault, but nobody is told that the connection is back: the alert says that it is no longer watched, a ticket stays open, and the incident names how many never answered. [monitor: a_fault_says_how_many_of_its_devices_never_came_back] [alert: a_device_that_was_only_taken_aside_is_not_said_to_be_back, a_ticket_stays_open_when_the_device_was_only_taken_aside] [incidents: a_fault_that_ended_by_a_pause_says_so]
170. A pause goes out and comes in with the list; a copy of Uptime Kuma pauses only new devices. [base: a_pause_goes_out_and_comes_in_with_the_list]
171. A pace in the list that cannot be read is named and leaves no device out. [base: a_pace_that_cannot_be_read_leaves_no_device_out]
172. A building without devices stays chosen for a way to alert. [web: a_way_to_alert_has_its_own_wait_and_buildings]

## Device connections
173. At the first contact nothing is asked and no account is sent; an administrator confirms the fingerprint of the certificate first. Another certificate later gets no account either, and only the fingerprint that stood on the page can be confirmed. [connect: a_controller_is_read_after_its_certificate_was_confirmed; another_certificate_gets_no_account_and_another_address_asks_for_it_again]
174. After one refused sign-in nothing is asked until a person looked at it, also when the refusal could not be written down at once; another name is no such look. An answer for a removed connection never reaches a new one. [connect: after_one_refused_sign_in_nothing_is_asked_until_a_person_looked; a_refusal_that_could_not_be_written_down_still_stops_and_an_old_answer_is_dropped]
175. A stored password or key is on no page and not in the log. Another address or another account asks for it again; an address without TLS is refused, and loopback, link-local and multicast addresses are never asked. [connect: a_controller_is_read_after_its_certificate_was_confirmed; another_certificate_gets_no_account_and_another_address_asks_for_it_again]
176. It only reads. A device that the maker reports as lost stands on the overview, not when the news is old; one that was taken out disappears. [connect: a_controller_is_read_after_its_certificate_was_confirmed]
177. A printer, a UPS, a storage or a switch is read by SNMP 1, 2c or 3 with questions that only read. Low toner and an open cover stand on the overview, also after an error of the device; a device that is silent for a time is lost, not removed. A slow device holds back no other. [connect: a_printer_says_what_it_needs, a_slow_device_holds_back_no_other_and_its_end_is_told]
178. A device that refuses the user of SNMP 3 is not asked again until a person tests or saves the connection. An answer to version 3 without a signature is not believed. [connect: a_device_that_refuses_is_left_alone_until_a_person_looked, an_answer_without_a_signature_is_no_device_of_version_3]
179. Addresses by name, number and range, at most 254; what cannot be read as an address is refused. Levels that a printer does not know are not shown as a number. [connect: addresses_are_read_one_by_one, levels_say_what_is_known]
180. An Omada controller is read with all its sites, by a client that only views: its devices, the ports of the switches and the Internet lines. A line with a cable and without Internet stands on the overview. The client secret goes out once per reading, after the certificate was confirmed; a refusal that stands inside a good answer, and an Omada ID that is not known, stop the asking like any other; an ID that cannot be one is told before anything is asked. [connect: an_omada_controller_is_read_with_all_its_sites, a_refused_omada_client_is_asked_once, an_omada_id_that_cannot_be_one_brings_out_no_secret]
181. The cloud of Cisco Meraki is read page by page with the key of an administrator who may only read: devices of all networks, the alerts of the maker, switch ports, Internet lines, sensors and the number of Wi-Fi clients. An organization whose API is off and a device that belongs to no network are left out. What the key may not read is missing and stops nothing else. [connect: the_cloud_of_meraki_is_read_page_by_page]
182. The key of a cloud only goes to an address of the maker, and only when this computer trusts the certificate; nobody is asked to confirm another one. A refusal stops the connection also if its text never comes whole, and a key that sees no organization any more shows as a fault; the devices stay. [connect: a_cloud_without_a_valid_certificate_gets_no_key, a_key_that_is_refused_or_sees_nothing_is_told]
183. A device says more in the own tables of its maker: serial number, firmware, processor, memory, temperatures, fans, power supplies, disks, volumes, tunnels and the battery of an old UPS card (Cisco, HP, Fortinet, Synology, QNAP, APC). A part with a fault stands on the overview, an empty place is no part, and a tunnel that sleeps is no alarm. [connect: makers_say_more_in_their_own_tables, access_points_of_a_controller_stand_one_by_one]
184. The access points of a controller (Ruckus, Aruba Instant, FortiGate) stand one by one with their place, at most 512 for one controller. A lost one is told by name; if the controller itself is silent, only the controller is missed and nobody says how its access points are. [connect: access_points_of_a_controller_stand_one_by_one]
185. Home Assistant shows the sensors, doors and locks of every maker: values with one name are one device, an alarm or a low battery stands on the overview, a start is no fault of the devices, and who moves or is where is not kept: nothing named like a person or a tracked phone, and no device with only a battery or a connection. An alarm is named also when the connection of the device is lost, and a smoke, gas, CO or water detector that does not say is not shown as on. Of more than 1000 devices those with an alarm are kept first, and the connection says that there are more. A list of states over the size limit is called too large. A refused token is asked once. [connect: home_assistant_shows_the_sensors_of_all_makers, values_with_one_name_are_one_device, no_person_phone_or_movement_is_stored, alarms_are_kept_first_and_a_cut_is_said, an_alarm_is_named_and_a_silent_detector_is_not_on, a_note_stands_once_on_a_device, an_answer_over_the_limit_is_called_too_large]

## Demo data
186. The demo tells its story in a file of its own: devices fail and come back, incidents begin and end, nothing is sent, the real data stays as it was, and switched off the file is gone. [demo: it_tells_its_story_in_its_own_file_and_leaves_nothing_behind]
187. A form opened on demo data changes nothing once the demo is off, and a form of real data changes nothing while it is on. Tried by hand in Chrome and Firefox.
188. While the demo is on, every page and TV says DEMO; roles, log, settings and ways to alert show real data and say so; a device connection cannot be added.

## Installer, on Windows Server 2022 and 2025 [install/proof.ps1]
86. What is missing is named and nothing is changed: the module, a port in use, a certificate.
87. A folder that an ordinary user filled, or can replace, is refused for the programs and for the data; so are a link, a folder in use for something else and a whole drive. An empty one is made anew.
88. The service runs with its own account; four accounts may open the data, nobody else; only administrators change the programs, wherever they lie.
89. Windows is asked for the sign-in; a made-up user header and a way round IIS give nothing; the program listens on this computer only.
90. A killed service and a killed web program are started again.
91. An update keeps roles and devices. A version that does not start: back to the one before with its data.
92. A version whose service spoils the data and crashes again and again: back to the one before, with its data and without a file of the other version, and the service starts by itself again.
93. An update that was cut off goes on when the script is started again, with the data of before. If somebody switched the product on since then or the data is newer, the script changes nothing and asks; going on by the word of a person sets the newer data aside and never deletes it.
94. Removed: the data stays, the firewall rule goes. Installed again: the data is used.
95. Another site: no request fails, IIS is not restarted, and only the module of Microsoft, when it is new, gives it a fresh process.

## Find devices
189. A range of a private network with at most 1024 addresses is taken, as `a.b.c.d/22` to `/32` or `a.b.c.d-e`. A public, too large or misspelled one is refused with a sentence that says what is allowed. [monitor: only_private_ranges_of_a_size_are_looked_at]
190. A look finds an open port and writes the result; the ticked device is taken into the list once, however often it is taken; another device with a name that is there is added beside it and the first one is not changed. [monitor: a_look_finds_the_open_port_and_the_device_is_taken_in_once]
191. One look at a time. After a stop nothing more is written into the look; a look that a restart cut off is closed and says so. [monitor: a_look_finds_the_open_port_and_the_device_is_taken_in_once]
192. Only an administrator starts a look, and the log holds who and which range. While demo data is shown, the start is refused. Not tried by hand yet.
193. A stopped look keeps what was found until about a second before, and the last 20 looks are kept. Not tried yet.
194. A look at 1024 addresses of a real network ends, shows how far it is, and the devices watched meanwhile are asked as before. Not tried yet.

## Checks of services
195. A web page is good with status 200 to 399, or exactly the status typed, and with the text typed in what comes back; a 500, a missing text and a page that sends on more than 5 times are failures. A port takes a connection or not. Link-local, multicast and unspecified addresses are never asked. [probe: a_web_page_and_a_port]
196. A name server that answers well is believed; an answer that is cut off or whose pointer turns in a circle is a failure and nothing crashes; an expected value that is missing is a failure. [probe: a_name_asked_and_answers_that_are_broken]
197. A certificate that ends in 5 days, one that has run out, one for another name and one that nobody trusts are failures; a trusted-by-tick one with a long time left is good, and an https page notes its end. [probe: a_certificate]
198. Down only after two failures; incident and alert once, an answer to a question that was changed meanwhile is dropped, the end is told once. The incident and the message name the check and what is wrong. [probe: down_only_after_two_failures_and_the_end_is_told_once, its_words_reach_the_incident_and_the_message]
199. A check is added, shown, tried now, changed and removed; a wrong address and a name twice are refused; nothing of it stays after removing. [probe: a_check_is_added_shown_changed_and_removed]
200. While demo data is shown, adding and trying are refused; the demo shows a few made-up checks and the real file holds none. [demo: it_tells_its_story_in_its_own_file_and_leaves_nothing_behind; the refusal is not tested]

## Map, plan editor and signals
201. A plan with a device outside its floor, two devices in one rack unit, a rack in a rack or an unknown device is refused with the name of what is wrong. [plan: a_wrong_plan_is_refused]
202. Two people publish from the same plan: the second one is told and nothing is lost; every version can be read back. [plan: published_once_from_one_base_and_read_back]
203. The draft of one person changed in two tabs: the older tab is told and saves nothing over it. [plan: a_draft_is_not_lost_to_another_tab]
204. One switch takes what stands behind it along: one alarm with the cause, the place, the steps and what is cut off. [plan: one_alarm_for_a_fault_with_what_is_behind_it]
205. Lost packets, delay, drops and the devices that went away in the same faults come from plain answers alone. [monitor: plain_answers_tell_loss_drops_and_company]
206. The pages, scripts and styles of the map are served only to a signed-in person, the editor only to one who may work. [plan: served_at_its_addresses]
207. Every function of the editor, the device list, the map and the TV map used in Chrome and Firefox: see [USE-TEST.md](USE-TEST.md).
208. A switch tells by LLDP or CDP who is at the other end of each cable; an unknown phone is listed too. [connect: a_switch_tells_who_is_at_the_other_end_of_its_cables]
209. A cable that both ends tell is one line, and each device hangs on the one that is nearer to the way out. [plan: a_cable_told_by_both_ends_is_one_and_everything_hangs_on_what_is_nearer_to_the_way_out]
210. Maintenance that repeats is planned anew after each time; times that were missed while the server was off are left out. [base: what_comes_again_is_planned_anew_and_missed_times_are_left_out]
211. An open cover seen in two readings is one alarm and ends by itself; low toner only marks the map. [connect: a_device_that_says_it_has_a_fault_opens_one_and_ends_it]
212. Access points that are gone are one alarm for their controller, and smoke is told at the first reading. [connect: access_points_that_are_gone_are_one_fault_and_smoke_does_not_wait]
213. The first person is told at once and again while nobody takes the incident, the next one only after the time set there; both stop when it is taken. [alert: the_next_step_is_told_and_reminded_until_somebody_takes_it]
214. What was taken in time never reaches the next step, and reminders stop after 12. [alert: the_next_step_hears_nothing_of_what_was_taken_in_time_and_nobody_is_reminded_for_ever]
215. A UPS whose battery test failed and that then runs on battery is told at once as major, with the new trouble in front. The same kind is not told twice while it lasts, also when it is gone for one reading; the next kind is told once, at its second reading. [connect: a_ups_with_an_open_fault_that_loses_power_is_told_once_more_as_major]
216. A second failed disk of a storage is major; a failed fan beside a failed disk is told and is not. [connect: the_second_failed_disk_of_a_storage_is_major]
217. After the update a fault that was open before does not tell again what is not major. [connect: a_fault_that_was_open_before_the_update_only_tells_what_is_major]
218. An incident takes over the new words and the level of its fault; a level that a person chose stays. [incidents: a_fault_that_says_something_new_changes_its_incident_and_a_chosen_level_stays]
219. Something new about an open fault is told once by each way, also when its event is older than the last message or the clock was set back. [alert: something_new_about_an_open_fault_is_told_once_whatever_the_clock_says]
220. A UPS that loses power a second time while its fault is open is told again at once, when power was back for two readings; what is not major stays told. [connect: what_is_major_is_told_again_when_it_was_gone_for_two_readings_and_comes_back]
221. A failed disk that was gone for two readings and comes back is told again, once, at its second reading. [connect: a_failed_disk_that_was_gone_and_comes_back_is_told_again]
222. A new toner begins a new line: the date comes from the days after it. [history: a_new_toner_begins_a_new_line]
223. With fewer than 5 days, no clear direction or more than 180 days to go no date is given, and the page says why. [history: too_little_or_no_direction_gives_no_date]
224. Readings are kept by the hour for 14 days and by the day for 3 years; older rows go. [history: hours_become_days_and_the_old_ones_go]
225. The same reading counts once; old readings and devices that do not answer are not written down. [history: the_same_reading_counts_once_and_old_or_silent_devices_none]

## Messages of devices and new devices
226. Messages of RFC 5424 and RFC 3164 are read; control characters are taken out; broken bytes and too long messages do no harm, over TCP cut by lines or by length. [watch: both_formats_are_read_and_broken_bytes_are_harmless]
227. A sender that is not in the device list keeps nothing and is counted by address; 50 messages a second from one sender and 500 in all are the most, the rest is counted. [watch: a_stranger_keeps_nothing_and_a_flood_is_held_and_counted]
228. Ten failed sign-ins from one address open one incident and no second one; it ends after 15 quiet minutes. The oldest messages go first, by age and by number. [watch: ten_failed_sign_ins_are_one_fault_that_ends]
230. The receiver, switched on, takes messages over real UDP and TCP on this machine. [watch: heard_over_udp_and_tcp]
231. With demo data, messages are shown, and nothing of it is in the real file. [demo: it_tells_its_story_in_its_own_file_and_leaves_nothing_behind]
232. A real switch, router or firewall points its syslog at the server and its messages show under Device messages. Not tried yet.

## Lists of addresses, and the security team
234. An access point is lost, then five more: the fault says how many are lost with the new ones first, and one new alert goes out. [connect: access_points_that_are_lost_later_are_told_with_their_number]
235. A list of addresses holds one address on each line, with its ports and its name; a range, a public address, a wrong port or more than ten ports is refused with the number of the line. [monitor: a_list_holds_single_addresses_with_their_ports_and_names]
236. A list asks only the ports written beside the address, one address after the other. A device that is in the list gets only what was empty. [monitor: a_list_asks_its_own_ports_only_and_fills_what_was_empty]
237. Whole ranges are refused until an administrator switches them on, on Find devices and for SNMP connections. [monitor: a_look_finds_the_open_port_and_the_device_is_taken_in_once; connect: a_range_is_taken_only_when_it_is_allowed]
238. For the security team lists each connection with its protocol, port and pace, on the page and as a file, for administrators only. [demo: the_security_team_sees_every_connection]

## Servers
239. A server tells by Redfish its model, temperatures, fans, power supplies and disks, also an older iLO that keeps its disks elsewhere; one that is off is told. Only pages under /redfish/v1/ of the same address are read, and one refusal stops. [connect: a_server_tells_by_redfish_how_its_parts_are, the_disks_of_an_older_ilo_are_found_and_a_server_that_is_off_is_told, a_page_elsewhere_is_not_asked_and_one_refusal_stops]
240. A VMware host is read with its machines and stores; the password goes out once and the session is always ended. A full store and a failed power supply open one fault of the host; a machine that is switched off opens none. An account that sees no host is told so. [connect: an_esxi_host_is_read_with_its_machines_and_stores, an_account_that_sees_no_host_is_told_so_and_signs_out]
241. A real iLO, iDRAC, ESXi host and vCenter are read with an account that only reads. Not tried yet.
281. A page of parts that fails or may not be read hides these parts only: the server is read, an open fault of them stays, and the page says what was not read. [connect: a_page_of_parts_that_cannot_be_read_hides_neither_the_server_nor_an_open_fault]

## Infrastructure register, deadlines and restore proofs
242. The importer adds a row, changes it and finds it the same the second time; an empty value keeps what is there. [register: a_row_is_added_once_changed_and_kept_where_the_value_is_empty]
243. A wrong value or an unknown column is refused, the refusal names the column, and nothing is written. [register: a_refusal_names_the_column_and_writes_nothing]
244. A removed row stays in the table and comes back without its old values. [register: a_removed_row_stays_in_the_table_and_comes_back_without_its_old_values]
245. A reference to a row that is not there is a warning until the row is there. [register: a_reference_to_nothing_is_a_warning_until_the_row_is_there]
246. Rows hang on a device by device code or name and show on the page of the device; one device has one row of a kind. [register: rows_hang_on_devices_by_code_or_name_and_one_device_has_one_row_of_a_kind]
247. A deadline opens one fault when the number of days set by the administrator is reached, not again each day, and it ends when the date is moved. [register: a_deadline_is_told_once_on_its_day_and_ends_when_the_date_moves]
248. The number of days written on a row counts before the general one. [register: the_number_of_days_of_a_row_counts_before_the_general_one]
249. Contract, licence, certificate and UPS battery dates are deadlines with the person who is responsible; a removed device has none. [register: every_kind_of_date_is_a_deadline_with_who_is_responsible]
250. A reminder set aside by a person, or a removed row, ends the fault. [register: a_reminder_set_aside_or_a_removed_row_ends_the_fault]
251. A backup is due the set number of days after its newest restore test that worked, after the day in its row, or after it was written down; a newest test that failed makes it due at once; a backup that was removed and comes back has no test. [register: a_backup_is_due_until_a_restore_test_has_worked]
252. A restore test is written once, kept in its own history, and told to the control that it names. [register: a_restore_test_is_written_once_and_tells_the_control]
253. A reader sees the register and cannot change it. [register: only_an_operator_may_change]
282. Mail address and phone of a person are shown from operator up, in lists, files and the search, and never stand in the log. [register: how_to_reach_a_person_is_for_who_works_with_the_register_and_never_in_the_log]
254. The form adds, changes and removes a row and does not write over a change made meanwhile. [register: the_form_adds_changes_and_removes_and_does_not_write_over_another_change]
255. A list is searched, sorted with numbers in order, and taken out as CSV. [register: a_list_is_searched_and_sorted_by_numbers]
256. With demo data every page of the register has something to show in both languages. [register: the_demo_fills_every_page_in_both_languages]
257. A restore test that worked sets the last test day of the control and adds the evidence once. [risk: a_restore_that_worked_sets_the_day_and_adds_the_evidence_once]
258. A restore test that did not work is added as evidence and does not move the day. [risk: a_restore_that_did_not_work_is_evidence_and_does_not_move_the_day]
259. An older proof never moves the day back; an unknown control code changes nothing and stands in the log. [risk: an_older_proof_never_moves_the_day_back_and_an_unknown_code_changes_nothing]
260. When the evidence is full, old lines of the register make room and what a person wrote stays. [risk: a_full_evidence_drops_old_lines_of_the_register_and_never_what_a_person_wrote]

## On duty, instructions and the change calendar

261. The turn of a rotation passes on at its hour of change; an exception replaces only who is on duty then. [alert: the_turn_passes_on_at_the_hour_of_change_and_an_exception_replaces_one]
284. Two who change with each other both have duty; who stands in can be replaced too. [alert: two_who_change_with_each_other_both_have_duty_and_who_stands_in_can_be_replaced]
262. Outside the weekdays and hours, after the last day and with an empty or broken rotation nobody is on duty. [alert: a_gap_and_an_empty_or_broken_rotation_leave_nobody]
263. The ways of people who are not on duty are quiet; a way of nobody stays as it was. [alert: only_the_person_on_duty_hears_and_a_way_of_nobody_stays_as_it_was]
264. With nobody on duty, or no way to who is on duty, all of the roster are told and the pages say so. [alert: with_nobody_on_duty_or_no_way_to_the_one_on_duty_the_whole_roster_is_told]
265. A change of duty in an open fault tells the new one; the end also reaches who was told before; nothing twice. [alert: a_change_of_duty_in_an_open_fault_tells_the_new_one_and_the_end_reaches_both_once]
283. A fault that the way of who is on duty does not tell (only major, only when everything is down) goes to the roster, and the page says so. [alert: a_fault_that_the_way_of_the_one_on_duty_does_not_tell_goes_to_the_roster]
266. Taking in a person or exception twice changes nothing; a person with a rotation or way is not removed. [alert: saved_twice_is_once_and_what_is_still_used_is_not_removed]
267. The calendar file of 90 days names who is on duty. [alert: the_calendar_file_names_who_is_on_duty]
268. An incident shows the instruction that fits best: device, then trouble, then kind of device. [incidents: the_one_that_fits_best_is_shown]
269. An instruction saved twice is one; an unclear one is refused. [incidents: saved_twice_is_one_instruction_and_an_unclear_one_is_refused]
270. Without the second person a plan holds alarms as before; maintenance that was there counts as approved. [base: without_a_second_person_a_plan_holds_as_before]
271. With it, alarms come until another person approved; then none in the time, and again after it. [base: nothing_is_quiet_before_another_person_approved_it]
272. Nobody approves their own plan, not even by a direct call of the act. [base: nobody_approves_their_own_plan_not_even_by_a_direct_call]
273. A new time or other devices ask again; other words do not. [base: a_new_time_or_other_devices_ask_again_other_words_do_not]
274. A series keeps its answer; an unanswered one asks for its next time; a refused one never comes again. [base: a_series_keeps_its_answer_and_an_unanswered_one_asks_for_its_next_time, a_refused_plan_never_holds_and_never_comes_again]
275. A plan never approved is called off; an unreadable setting counts as on. [base: a_plan_that_was_never_approved_is_called_off_not_over, an_unreadable_setting_counts_as_on]
276. The calendar marks what overlaps on a device or on one behind it. [base: what_is_behind_a_device_clashes_with_it]
277. Every page of every part opens in both languages, with demo data and without any. [demo: every_page_opens]
278. While ranges are off, a saved connection with a range asks nobody new and a waiting look is refused; outside private networks no range is ever asked. [connect: a_range_that_was_saved_is_not_asked_while_ranges_are_off, a_range_outside_private_networks_is_never_asked; monitor: no_range_is_asked_after_it_was_switched_off]
279. A change of somebody else to the same field of a device is not written over; a draft of the map is in the log when it is begun and when it is dropped. [plan: a_device_changed_by_somebody_else_is_not_written_over, a_draft_is_in_the_log_when_begun_and_dropped]
280. An address that may never be asked is refused when it is typed. [probe: a_check_is_added_shown_changed_and_removed]

## Set up from Excel
285. A trial writes nothing; the sample imports, and a second import adds and changes nothing. [setup: the_sample_is_tried_without_a_trace_imported_and_a_second_time_adds_nothing]
286. Each sheet alone imports; codes are looked up in what was imported before. [setup: each_sheet_alone_takes_what_the_ones_before_brought]
287. Rows marked MẪU stop a real installation, every error is listed, nothing is written and no copy made. [setup: example_rows_stop_a_real_installation_and_every_error_is_listed]
288. One wrong cell or a repeated code keeps the other rows out too. [setup: one_wrong_cell_writes_nothing_of_the_other_rows]
289. A range, network or list of addresses is an error of its cell; a page or port of one host is one address. [setup: a_range_in_any_form_is_not_an_address]
290. Changes by hand stay when the file did not change, an empty cell keeps, nothing is deleted. [setup: hand_edits_stay_empty_cells_keep_and_nothing_is_deleted]
291. Typed sheets, unknown sheets and columns are listed; no password is read. [setup: typed_sheets_and_unknown_things_are_listed_and_no_password_is_read]
292. The way back puts every table back, keeps the present state as a copy, and is done once. [setup: the_way_back_puts_every_table_back_as_it_was]
293. A way back asked more than 10 minutes ago is void. [setup: a_wish_to_go_back_that_waited_ten_minutes_is_void]
294. Without a copy nothing is written; the demo has neither copy nor way back. [setup: without_a_copy_nothing_is_written_and_the_demo_has_neither]
295. Too large, not a workbook, a zip that grows, or no sheet of ours is refused. [setup: too_large_not_a_workbook_and_a_zip_that_grows_are_refused]
296. A formula gives its stored value only. [setup: a_formula_gives_its_stored_value_only]
297. Circles in "Nối qua" and "Mã máy chủ chứa" are errors of their rows. [setup: circles_are_errors_of_their_rows]
298. Hours of a date are kept; another way of writing a date is an error. [setup: hours_of_a_date_are_kept_and_another_way_of_writing_it_is_an_error]
299. A limit of a module is an error of the row. [setup: a_limit_of_a_module_is_an_error_of_the_row]
300. The confirmation counts for the last import only: another one, an unknown or an empty one goes back nowhere; pressed twice is one wish; two imports in one second have two copies. [setup: a_confirmation_counts_for_the_last_import_only_and_twice_is_once]
301. Rights, keys, screens, ways and links that were taken away since stay away after a way back; the log keeps every line; everybody signs in again. [setup: what_was_taken_away_since_the_import_does_not_come_back]
302. What changed between the trial and the import stops the import, without a copy left behind. [setup: what_changed_between_trial_and_import_stops_it_and_leaves_no_copy]
303. Two imports at once are both whole, or one is refused. [setup: two_imports_at_once_are_both_whole_or_one_is_refused]
304. A copy from before this part of the program can be used. [setup: a_copy_from_before_this_part_of_the_program_can_be_used]
305. A wish to go back that was open in a copy is void when the copy is used. [setup: a_wish_that_was_open_in_a_copy_is_void_when_the_copy_is_used]
306. What is there is taken over by its name and counts as changed; the same file once more makes no copy. [setup: what_is_there_is_taken_over_once_and_a_second_time_makes_no_copy]
307. The names of all rows come before an address. [setup: the_names_of_all_rows_come_before_an_address]
308. A name that another device has is refused and says what to do. [setup: a_name_that_another_device_has_is_refused_with_what_to_do]
309. Two long codes that begin alike stay two. [setup: two_long_codes_that_begin_alike_stay_two]
310. Each device that does not fit its rack is named, the others are not. [setup: each_device_that_does_not_fit_is_named_and_the_others_are_not]
311. By hand, as a release build: 2,000 new devices keep another writer waiting for less than 2 seconds. [setup: two_thousand_devices_hold_the_others_for_less_than_two_seconds]
312. Back from damaged data: the files are kept as they were. [base: back_from_damaged_data]
313. Nothing that is written while somebody goes back is lost without a word. [base: nothing_that_is_written_while_somebody_goes_back_is_lost_without_a_word]
314. The data from before the last three ways back is kept. [base: the_data_from_before_the_last_three_ways_back_is_kept]
315. A job that has to be alone is, and all others begin anew after it. [base: a_job_that_has_to_be_alone_is_and_all_others_begin_anew_after_it]

## Events of Windows and of SR Vigil
316. Only the named events become messages; text inside an event cannot pose as one, and syslog text cannot pose as an event. [watch: only_the_named_events_become_messages, words_never_make_an_event_and_events_are_not_read_as_words]
317. Many failed sign-ins from one address or to one account are one fault; each other event has its rule with name and first steps in both languages. [watch: many_from_one_address_or_to_one_account_is_a_fault, each_other_event_has_its_rule]
318. A backlog read late makes one fault; the computer named in the event is the device, two of one name are nobody. [watch: a_backlog_read_late_makes_one_fault, the_computer_named_in_the_event_is_the_device]
319. A look reads at most 500 events and keeps its place; a channel that may not be read is named with the line that allows it and the others go on. [watch: a_turn_keeps_its_place_and_reads_no_more_than_allowed]
320. Stopped half way, neither the messages nor the place are kept; a channel name that is none is refused. [watch: stopped_half_way_neither_messages_nor_the_place_are_kept, channel_names_are_checked]
321. On Windows, an event written by eventcreate is read once. [watch: an_event_written_by_eventcreate_is_read_once] Run on Windows Server 2022.
322. With the real Security log of a domain controller or a collector the events show and the rules fire. Not tried yet.

## Rights and patches
323. Lists with Vietnamese or English headings, any separator and a BOM are read; refused lines keep their number. [review: the_list_is_read_in_both_languages_with_every_separator_and_refused_lines_are_numbered]
324. A look writes nothing; the same list twice adds nothing; stopped half way, nothing stays. [review: a_look_writes_nothing_and_the_same_list_twice_adds_nothing, a_list_that_stops_half_way_leaves_nothing]
325. A group not named, or with a refused line, keeps who it had; so does a line without an account, or with a stray quote. [review: a_group_not_named_or_with_a_refused_line_keeps_who_it_had, a_line_without_account_or_with_a_stray_quote_ends_nobody]
326. A new member of a group with high rights is shown on top and is one fault. [review: a_new_member_is_shown_on_top_and_is_one_fault]
327. A review closes only with every line answered, by an operator or more, and is proof of its control; the CSV is safe against formulas. [review: a_review_closes_only_when_every_line_has_an_answer_and_is_a_proof]
328. A line to remove stays a task until a later list lacks it. [review: a_line_to_remove_stays_a_task_until_a_later_list_lacks_it]
329. An overdue review is one low fault, ended when closed. [review: an_overdue_review_is_one_low_fault_ended_when_closed]
330. Account names show to an operator or more only and are in no log. [review: account_names_are_for_an_operator_only]
331. Machines are matched by name, then address; an unknown one is listed, never made. [review: machines_are_matched_by_name_then_address_and_never_made]
332. No data is "not known", never good; critical devices first, then by days over the limit. [review: no_data_is_not_known_and_critical_devices_over_their_limit_come_first]
333. One fault per device over its limit, ended by newer data; older data is not taken. [review: one_fault_per_device_over_its_limit_ended_by_newer_data] A machine that does not answer keeps its last numbers and its fault. [review: a_machine_that_does_not_answer_keeps_what_is_known]
334. The two PowerShell lines run against a real Active Directory and real machines and their files are read. Not tried yet.
