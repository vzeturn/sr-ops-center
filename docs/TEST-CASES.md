# Test cases of release 1

Written before the code. The name in square brackets is the test that holds the case; a case without a test is open.

## Monitoring
1. One lost answer changes nothing. Three in a row are a loss that began with the first of them; two good answers in a row end it at the first of them. [monitor: one_or_two_lost_answers_change_nothing; three_lost_answers_are_a_loss_from_the_first_of_them; it_is_back_from_the_first_of_two_good_answers]
2. A device that was never measured is "waiting": not green, not counted as responding. [monitor: a_device_that_never_answered_is_waiting_and_not_lost]
3. Maintenance: a loss opens no fault. If the device is still silent when maintenance ends, the fault begins at that moment. [monitor: maintenance_opens_no_fault_and_its_end_does]
4. A whole area without an entered order is one fault. A device and those behind it are one fault. Two areas are two faults. Everything silent at once says that the server itself may have lost its network. [monitor: a_whole_area_without_an_order_is_one_fault; a_device_and_those_behind_it_are_one_fault; everything_silent_is_one_fault]
5. A device that joins later belongs to the same fault; two faults that turn out to be one are joined; the fault ends with its last device. [monitor: later_devices_join_and_two_faults_become_one]
6. The service restarts during a fault: it is the same fault afterwards, with the first start time. [monitor: a_restart_during_a_fault_keeps_the_fault]
7. The service stood still for an hour: that hour counts neither as reachable nor as lost. [monitor: availability_equals_the_calculation_by_hand]
8. Slow: only after five minutes above the usual value, only with enough history, and never because of one ordinary device. [monitor: slow_only_after_five_minutes_above_the_usual_value; without_history_nothing_is_slow]
9. Availability equals a calculation by hand, over a gap, a maintenance and an open loss. [monitor: availability_equals_the_calculation_by_hand]
10. A device is deleted, moved or gets another address while it is silent: nothing stays open for ever. [monitor: a_removed_or_changed_device_leaves_nothing_open]
11. An order that closes a circle is refused, and harmless if it is in the data. [base: a_circle_is_refused_and_harmless_in_the_data]

## Wall pages
12. No name, address or account of a device leaves the server on a TV address, in any state. [web: no_name_or_address_of_a_device_leaves_the_server_in_any_state]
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
