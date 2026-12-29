# VYRON : la stratégie de tests

*Ce que chaque partie de VYRON doit prouver, par quel test, et ce qui n'est pas encore prouvé (P0-12, 29/12/2026). La demande est celle de [la vision](../architecture/vision-plateforme.md), section 10.*

Il n'y a pas d'objectif en pourcentage : un pourcentage monte avec des tests faciles. L'objectif est cette liste. Chaque comportement critique y nomme les tests qui le prouvent.

La liste ne peut pas mentir en silence : `crates/vyron-core/tests/strategy.rs` relit cette page et le code à chaque envoi. Un test renommé, retiré ou ignoré se voit, et une ligne sans test doit dire ce qui manque.

## Les six niveaux

| Niveau | Ce qu'il prouve | Où |
|---|---|---|
| L1, unitaire | Une fonction fait ce qu'elle dit | Dans chaque crate, à côté du code |
| L2, entre crates | Plusieurs parties ensemble, avec de vrais fichiers et de vrais programmes | `crates/*/tests` |
| L3, contrats | Ce qui est partagé ou écrit sur le disque ne change pas sans nouvelle version | `crates/vyron-core/tests/contracts.rs`, et les exemples gardés de chaque version |
| L4, interface et parcours | Ce qu'une personne fait, au clavier et à la souris, de bout en bout | `crates/vyron-ui/tests` |
| L5, sécurité et isolation | Ce qui doit être refusé l'est | [Le modèle de menaces](../security/threat-model.md), qui a sa propre liste |
| L6, charge, endurance et récupération | VYRON tient longtemps, et ne perd rien quand il s'arrête | Les lignes « Récupération » et « Endurance » plus bas, et [les gros projets](performance-targets.md) |

La CI joue ces tests sous Linux, Windows et macOS. Les vrais serveurs de langage, débogueurs, bases de données et conteneurs ne sont joués que sous Linux.

## Agents et IA

| Point | Ce qui doit être vrai | Tests | Ce qui manque |
|---|---|---|---|
| Q-01 | Une permission non accordée est refusée | `vyron-platform-core::each_level_keeps_its_promise` `vyron-platform-core::a_worse_fact_never_gives_a_looser_answer` `vyron-agent::a_mission_that_acts_stays_in_its_folders` `vyron-core::whoever_looks_at_a_fact_asks_the_rule` | |
| Q-02 | Un secret est vu avant de partir vers un modèle | `vyron-agent::secrets_do_not_reach_the_model` `vyron-agent::a_secret_typed_in_the_task_does_not_leave` `vyron-agent::a_secret_of_the_context_is_hidden_in_the_request` | Un secret sans forme connue ni nom parlant n'est pas reconnu |
| Q-03 | Une mission s'arrête, avec tout ce qu'elle a lancé | `vyron-agent::stopping_a_mission_stops_all_it_started` `vyron-agent::stop_does_not_wait_for_an_agent_that_does_not_listen` | |
| Q-04 | Un agent qui tombe en panne ne perd rien et ne bloque personne | `vyron-agent::a_crash_in_the_middle_loses_nothing` `vyron-acp::an_agent_that_does_not_answer_is_given_up` `vyron-ui::a_mission_cut_by_the_end_of_vyron_is_resumed` | Essayé avec des agents fabriqués, pas avec un vrai agent externe (P0-11) |
| Q-05 | Deux agents ne s'écrasent pas | `vyron-agent::two_missions_change_one_file_one_after_the_other` `vyron-agent::two_missions_never_wait_for_each_other` `vyron-agent::what_changed_on_both_sides_is_a_clash` | |
| Q-06 | « Terminé » veut dire prouvé | `vyron-agent::only_tests_run_after_the_last_change_prove_it` `vyron-agent::a_mission_without_a_test_after_its_changes_is_not_proved` | |
| Q-07 | La même question donne le même contexte au modèle | `vyron-agent::the_same_question_gives_the_same_context` | La réponse d'un modèle varie : seul ce que VYRON lui donne est reproductible |

## Workflows

| Point | Ce qui doit être vrai | Tests | Ce qui manque |
|---|---|---|---|
| Q-08 | Des étapes qui s'attendent en cercle sont refusées, avec leur ligne | `vyron-workflow::a_file_that_goes_round_is_refused_with_its_line` | |
| Q-09 | Un workflow tué n'importe où reprend et finit pareil | `vyron-workflow::killed_anywhere_it_goes_on_to_the_same_end` | |
| Q-10 | L'arrêt ne laisse aucun programme | `vyron-workflow::stopped_while_several_run_it_leaves_no_program` | |
| Q-11 | Les étapes indépendantes avancent ensemble | `vyron-workflow::the_steps_that_wait_for_nobody_run_together` | |
| Q-12 | L'échec d'une étape arrête la suite et se dit | `vyron-workflow::the_first_failure_stops_the_rest` `vyron-workflow::a_branch_that_fails_lets_the_others_end_and_starts_nothing_more` | |
| Q-13 | Un fichier gardé est bien celui qui a été fabriqué | `vyron-artifacts::a_file_that_changed_since_is_refused_and_nothing_is_given` `vyron-artifacts::a_version_whose_list_changed_is_not_one_any_more` | |
| Q-14 | Une clé n'arrive qu'à son étape et ne s'affiche jamais | `vyron-workflow::a_key_reaches_its_step_only_and_is_seen_nowhere` `vyron-workflow::the_keys_are_never_shown` | |

## Collaboration

Le serveur d'une équipe et la fenêtre qui s'en sert ont leurs essais, contre un vrai serveur sur cet ordinateur. Les autres lignes prouvent la même chose là où VYRON parle déjà à un autre ordinateur : les projets en ligne et par SSH.

| Point | Ce qui doit être vrai | Tests | Ce qui manque |
|---|---|---|---|
| Q-15 | Un conflit se voit et se règle, sans rien perdre | `vyron-ui::a_conflict_is_opened_solved_with_the_bar_and_published` `vyron-git::a_taking_in_cut_at_any_step_can_be_taken_back` `vyron-understand::two_branches_that_wrote_apart_lose_nothing` `vyron-ui::a_merge_keeps_the_notes_of_both_branches` | |
| Q-16 | Sans réseau, on continue ; au retour, ce qui attendait part | `vyron-ui::what_is_saved_without_a_connection_leaves_once_it_is_back` `vyron-ui::a_copy_opens_without_a_connection` `vyron-ui::git_there_comes_back_with_the_connection` `vyron-server::one_who_comes_back_hears_what_they_missed_once` `vyron-server::what_is_written_without_a_connection_goes_later` | |
| Q-17 | Un accès retiré se dit, et n'est pas réessayé en silence | `vyron-ui::an_expired_token_is_given_again` `vyron-ui::a_token_that_is_refused_is_not_kept` `vyron-server::a_right_taken_back_is_gone_at_once` | |
| Q-18 | Deux fenêtres à la fois ne s'effacent rien | `vyron-settings::two_windows_do_not_erase_each_other` `vyron-journal::several_windows_write_in_one_chain` `vyron-artifacts::two_windows_that_keep_at_once_lose_nothing` | |
| Q-19 | L'ordre des événements ne change pas le résultat | `vyron-server::those_who_write_at_once_lose_nothing` `vyron-ui::the_order_of_those_told_changes_nothing` `vyron-ui::files_told_amid_an_event_wait_for_its_end` | |
| Q-20 | Une équipe ne voit rien d'une autre | `vyron-server::a_team_is_not_there_for_another` | |

## Extensions

| Point | Ce qui doit être vrai | Tests | Ce qui manque |
|---|---|---|---|
| Q-21 | Une extension malformée est refusée | `vyron-extensions::refuses_what_it_cannot_trust` | |
| Q-22 | Trop de mémoire ou trop de calcul l'arrête | `vyron-extensions::a_module_that_runs_away_is_stopped` `vyron-extensions::a_module_that_reads_files_without_end_is_stopped_on_time` | |
| Q-23 | Une permission non donnée est refusée | `vyron-extensions::a_permission_it_does_not_have_is_refused` `vyron-extensions::it_reads_the_project_only_if_allowed_no_secret_and_nothing_outside` | |
| Q-24 | Une signature fausse est refusée | `vyron-extensions::what_changed_since_it_was_signed_is_refused` `vyron-extensions::only_the_same_one_takes_the_place` | |
| Q-25 | Une extension d'hier marche encore | `vyron-extensions::there_is_one_for_each_version` `vyron-extensions::api_1_0_reads_writes_and_says` | |

## Récupération

| Point | Ce qui doit être vrai | Tests | Ce qui manque |
|---|---|---|---|
| Q-26 | Tué à tout moment, VYRON retrouve ce qui était gardé ; un fichier en cours d'enregistrement est entier | `vyron-ui::killed_at_any_moment_it_finds_its_work` `vyron-git::killed_while_it_takes_in` | Une coupure de courant, où le disque lui-même perd ce qu'il disait écrit, n'est pas jouée |
| Q-27 | Un fichier de VYRON abîmé est mis de côté et dit | `vyron-journal::a_damaged_file_is_set_aside_and_said` `vyron-settings::a_file_cut_anywhere_loses_no_folder` `vyron-extensions::a_damaged_file_is_set_aside_and_its_copy_read` | |
| Q-28 | Le projet, ses onglets et le curseur reviennent | `vyron-ui::the_session_comes_back` | |
| Q-29 | Un texte non enregistré revient, même après une panne | `vyron-ui::unsaved_work_comes_back_after_a_crash` `vyron-ui::two_texts_of_the_same_file_both_come_back` | Ce qui a été tapé dans les deux dernières secondes peut manquer |
| Q-30 | Un index abîmé se refait seul | `vyron-agent::a_damaged_index_makes_itself_again` | |

## Endurance

| Point | Ce qui doit être vrai | Tests | Ce qui manque |
|---|---|---|---|
| Q-31 | Une longue journée ne laisse ni fil, ni fichier ouvert, ni mémoire | `vyron-ui::a_long_day_leaves_nothing_behind` | Compté sous Linux seulement ; ailleurs, la journée est jouée sans compter |

## Pour publier une version

Ces lignes complètent [quand et comment publier](release-criteria.md).

| Point | Ce qui doit être vrai | Tests | Ce qui manque |
|---|---|---|---|
| Q-32 | Aucune faille connue dans les dépendances | `vyron-core::a_version_waits_for_every_check` `vyron-core::only_the_dependencies_are_checked_every_day` | |
| Q-33 | Aucun secret dans les journaux | `vyron-app::the_http_client_never_writes_a_whole_address` `vyron-journal::secrets_are_masked_and_long_texts_cut` `vyron-workflow::the_last_lines_are_kept_without_their_secrets` | |
| Q-34 | Aucun contournement des permissions | `vyron-core::whatever_starts_a_program_asks_first` `vyron-core::a_tool_that_decides_alone_is_caught` | |
| Q-35 | Les mises à jour sont signées, et vérifiées avant d'être installées | `vyron-update::a_manifest_signed_by_another_key_is_refused` `vyron-ui::a_release_signed_with_another_key_is_not_offered_nor_downloaded` | |
| Q-36 | Une fabrication refaite depuis son commit donne la même chose, ou dit pourquoi non | `vyron-workflow::made_again_from_its_commit_it_is_the_same` `vyron-workflow::what_differs_is_told_with_what_was_not_the_same` | Les paquets de VYRON eux-mêmes ne sont pas refaits et comparés |
| Q-37 | Un échec n'est jamais montré comme un succès | `vyron-agent::tests_cut_by_the_limit_have_not_passed` `vyron-tools::nothing_is_sent_when_the_list_cannot_be_signed` `vyron-core::a_red_test_is_red_in_the_script` | |
| Q-38 | Les installateurs sont signés par Apple et Microsoft | | Rien : il faut un compte chez chacun (question 5 de [la feuille de route](../feuille-de-route-4.0.md)) |

## Corriger un défaut

Une correction arrive avec un test qui échouait avant elle. Un test ne se retire pas et ne s'affaiblit pas pour passer au vert. Quand ce qu'il demande n'est plus vrai, le commit dit pourquoi.
