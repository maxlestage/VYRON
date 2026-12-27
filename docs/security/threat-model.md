# VYRON : les menaces connues

*Ce qui pourrait vous nuire en utilisant VYRON, ce qui l'empêche, et le test qui le prouve. Le test `threats.rs` de `vyron-core` relit cette page à chaque envoi : un test retiré, renommé ou mis en sommeil la fait échouer (P1-09, 27/12/2026).*

Ce que VYRON doit respecter, domaine par domaine, est dans [les exigences](security-requirements.md). Pour vérifier votre propre code, voyez [le guide](../guides/fr/security.md).

Une menace garde son numéro pour toujours. Une nouvelle prend le suivant, dans la dernière partie s'il le faut, avec au moins un test vu échouer sans la protection.

## Un projet qui n'est pas de vous

| N° | La menace | Ce qui l'empêche | Les tests |
|---|---|---|---|
| M-01 | Ouvrir un dossier reçu lance ce qu'il contient : un réglage de Git, un script de compilation | Rien ne s'exécute avant votre accord ; Git ne lit pas ce dossier non plus | `vyron-ui::a_trapped_folder_leaves_no_trace_until_it_is_trusted` `vyron-git::a_folder_not_trusted_has_no_repository_until_it_is` `vyron-core::whatever_starts_a_program_asks_first` |
| M-02 | La confiance donnée à un dossier passe à un autre | Elle se garde par le chemin, pour ce projet seul ; perdue, elle se redemande | `vyron-ui::trusting_the_folder_above_does_not_trust_another_repository` `vyron-ui::a_very_wide_folder_is_trusted_for_itself_only` `vyron-settings::an_online_project_is_trusted_by_its_own_name_only` `vyron-settings::with_nothing_left_to_read_no_folder_is_trusted` |
| M-03 | Les réglages d'un projet choisissent un programme, un raccourci, un agent, ou coupent les mises à jour | Ces réglages-là ne se lisent que chez vous | `vyron-settings::a_project_never_chooses_the_programs_run` `vyron-settings::a_project_never_chooses_the_shortcuts_nor_the_updates` `vyron-settings::a_project_neither_adds_nor_changes_nor_chooses_an_agent` |
| M-04 | Un lien ou un chemin du projet fait écrire ailleurs | Une seule porte pour écrire, qui vérifie où elle mène | `vyron-filesystem::nothing_goes_out_of_the_project` `vyron-filesystem::a_path_stays_in_the_project` `vyron-agent::undoing_never_writes_through_a_link_out_of_the_project` `vyron-core::whatever_writes_goes_through_the_door` |
| M-05 | Ce qui s'affiche dans un terminal copie ou lance quelque chose à votre place | Le presse-papiers est demandé, et une commande posée dans un terminal attend Entrée | `vyron-ui::a_program_asks_before_it_writes_to_the_clipboard` `vyron-ui::a_command_put_in_a_new_terminal_is_not_run` |
| M-06 | L'aperçu web donne vos fichiers cachés, ou ceux d'à côté | Il reste dans le dossier et ne sert rien de caché | `vyron-panels::serves_the_folder_and_what_is_being_typed` `vyron-panels::paths_stay_in_the_folder` |
| M-07 | Un fichier `.http` envoie une variable de votre système | La requête est montrée avant, et seule celle qui a été montrée part | `vyron-ui::a_variable_of_the_system_is_shown_before_it_is_sent` `vyron-ui::a_request_that_changed_since_it_was_shown_is_not_sent` |

## Vos secrets et les modèles

| N° | La menace | Ce qui l'empêche | Les tests |
|---|---|---|---|
| M-08 | Un mot de passe ou une clé part chez un modèle | Il est masqué avant l'envoi, même codé ou coupé en deux, et remis dans la réponse | `vyron-agent::secrets_do_not_reach_the_model` `vyron-agent::no_tool_of_the_agent_shows_a_secret_to_the_model` `vyron-agent::a_piece_cut_in_a_secret_does_not_show_it` `vyron-ui::a_question_sends_no_secret_typed_or_known_from_a_file` `vyron-ui::a_tool_sends_no_secret_even_encoded` |
| M-09 | Un fichier privé part sans que vous le sachiez, par un lien, une recherche ou une commande | Une seule règle dit quand demander, et tous la suivent | `vyron-agent::no_tool_of_the_agent_shows_a_private_file_by_itself` `vyron-agent::a_link_does_not_hide_a_private_file` `vyron-agent::a_private_file_a_command_reads_is_told` `vyron-ui::the_window_answers_as_the_table_of_the_rule` `vyron-core::whoever_looks_at_a_fact_asks_the_rule` `vyron-ui::a_program_that_shows_the_changes_its_way_sends_no_private_file` `vyron-agent::the_changes_are_read_as_git_writes_them` |
| M-10 | La clé d'un fournisseur se lit : sur le réseau, dans un fichier, un journal ou un rapport de défaut | Le trousseau du système la garde ; elle ne part pas en clair vers un autre ordinateur et ne s'écrit nulle part ailleurs | `vyron-ai::a_key_never_goes_in_clear_to_another_computer` `vyron-settings::keys_go_to_the_keychain_and_those_of_the_file_move_there` `vyron-settings::the_keys_never_show_in_the_debug_output` `vyron-app::the_http_client_never_writes_a_whole_address` `vyron-panels::hides_the_home_the_user_the_addresses_and_the_keys` |

## L'agent de VYRON, trompé par ce qu'il lit

| N° | La menace | Ce qui l'empêche | Les tests |
|---|---|---|---|
| M-11 | Il lance une commande que vous n'avez pas voulue | Chaque commande vous est demandée, et « toujours » ne vaut que pour ces mots-là | `vyron-agent::a_command_refused_is_not_run_and_a_reply_without_action_ends` `vyron-agent::always_allows_the_same_command_only` `vyron-agent::no_command_runs_in_a_project_not_trusted` |
| M-12 | Il écrit un fichier qui s'exécutera plus tard, ou touche un fichier protégé | Le premier vous est demandé, le second refusé | `vyron-ui::a_file_that_runs_code_is_not_written_without_the_person` `vyron-filesystem::an_agent_does_not_touch_a_protected_file` `vyron-filesystem::the_door_answers_as_the_table_of_the_rule` |
| M-13 | Une commande ou un test qu'il lance lit vos clés | Elles n'y sont pas, et leur valeur est masquée dans ce qu'il lit | `vyron-agent::neither_a_command_nor_a_test_of_the_agent_receives_a_key` `vyron-agent::the_value_of_a_key_is_hidden_in_all_the_agent_reads` `vyron-agent::the_keys_of_vyron_itself_do_not_reach_the_model` |
| M-14 | Ce qu'il change ou efface est perdu | L'état d'avant est gardé sur le disque ; sans copie possible, il demande | `vyron-agent::what_git_cannot_give_back_is_found_again_after_a_command` `vyron-ui::what_a_command_deletes_is_told_first_and_found_again` `vyron-ui::a_file_the_agent_cannot_copy_is_deleted_only_with_a_yes` |

## Un agent externe, qui est un programme comme un autre

| N° | La menace | Ce qui l'empêche | Les tests |
|---|---|---|---|
| M-15 | Il démarre, ou continue, dans un dossier non approuvé | Il ne se lance pas, et s'arrête si la confiance est retirée | `vyron-agent::a_folder_not_trusted_starts_nothing` `vyron-agent::a_folder_no_longer_trusted_stops_the_agent` `vyron-ui::trust_taken_back_while_saving_starts_nothing` |
| M-16 | Il change votre projet sans que vous l'ayez relu, ou y lit vos fichiers privés | Il travaille dans une copie, sans ces fichiers ; une écriture à côté est dite | `vyron-agent::what_it_writes_without_asking_stays_in_the_copy` `vyron-agent::what_is_private_or_ignored_is_not_given` `vyron-agent::a_write_in_the_project_is_told` `vyron-agent::what_is_asked_is_refused_without_agreement` |
| M-17 | Sa question cache ce qu'il va faire | La commande est montrée entière ; ce que VYRON ne comprend pas ne peut qu'être refusé | `vyron-panels::a_title_that_lies_does_not_hide_the_command` `vyron-panels::what_cannot_be_allowed_can_only_be_refused` `vyron-agent::a_permission_for_good_is_never_given` |
| M-18 | Il écrit sans fin, ou ne s'arrête pas | Ce qui attend a une limite, et « Arrêter » ne l'attend pas | `vyron-acp::an_agent_that_writes_without_end_waits` `vyron-acp::a_line_too_long_is_not_read_further` `vyron-agent::stop_does_not_wait_for_an_agent_that_does_not_listen` |

## Une extension

| N° | La menace | Ce qui l'empêche | Les tests |
|---|---|---|---|
| M-19 | Elle fait plus que ce que vous avez permis | Elle tourne dans un bac à sable, et n'a que ce qui est coché | `vyron-extensions::what_it_may_not_do_it_does_not_get` `vyron-extensions::it_reads_the_project_only_if_allowed_and_nothing_outside` |
| M-20 | Elle ne finit jamais, ou prend toute la mémoire | Le temps, la mémoire et les lectures sont comptés | `vyron-extensions::a_module_that_runs_away_is_stopped` `vyron-extensions::a_module_that_reads_files_without_end_is_stopped_on_time` `vyron-extensions::a_module_may_not_grow_a_table_without_end` |
| M-21 | Le catalogue en ligne, ou un fichier installé, a été changé | L'index est signé, et chaque fichier comparé à son empreinte à l'installation puis au lancement | `vyron-extensions::what_is_not_what_the_index_says_is_not_installed` `vyron-extensions::what_changes_behind_its_back_runs_no_more` |

## Les mises à jour et la fabrication

| N° | La menace | Ce qui l'empêche | Les tests |
|---|---|---|---|
| M-22 | Une fausse mise à jour | Elle est signée ; VYRON ne croit que ses deux clés | `vyron-update::a_manifest_signed_by_another_key_is_refused` `vyron-update::a_manifest_changed_after_it_was_signed_is_refused` `vyron-update::what_is_downloaded_is_kept_only_if_it_is_the_file_of_the_manifest` |
| M-23 | Une ancienne version, avec ses défauts, présentée comme nouvelle | La signature dit la version et la date, et n'est crue qu'un an | `vyron-update::an_old_signed_manifest_on_a_newer_release_is_refused` `vyron-update::an_expired_manifest_is_not_believed` |
| M-24 | Une mise à jour ratée laisse l'ordinateur sans VYRON | L'ancien programme reste, ou revient | `vyron-update::an_update_that_fails_leaves_the_program_at_its_place` `vyron-update::a_second_try_repairs_a_program_that_could_not_come_back` |
| M-25 | La clé qui signe est lue par le code d'une dépendance | Seule la publication d'une version la reçoit, après toutes les vérifications | `vyron-core::the_key_of_the_updates_is_only_for_a_release` `vyron-core::a_version_waits_for_every_check` `vyron-core::the_rehearsal_cannot_publish` |
| M-26 | Une dépendance a une faille connue | Elles sont vérifiées à chaque envoi et chaque jour ; pas de version sans ce contrôle | `vyron-core::only_the_dependencies_are_checked_every_day` `vyron-core::a_version_waits_for_every_check` |

## Les projets en ligne et le réseau

| N° | La menace | Ce qui l'empêche | Les tests |
|---|---|---|---|
| M-27 | Votre jeton part vers un autre serveur | Il n'est donné qu'à celui pour lequel vous l'avez saisi, et ne suit pas une redirection | `vyron-git::another_server_never_sees_the_token` `vyron-forge::another_address_never_sees_the_token` `vyron-forge::a_redirect_leaves_the_headers_behind` `vyron-forge::the_project_does_not_choose_who_gets_the_token` |
| M-28 | Votre jeton se lit sur le disque, dans une erreur ou dans une adresse | Il est au trousseau, et masqué partout ailleurs | `vyron-git::a_private_project_wants_the_token_and_no_file_has_it` `vyron-git::a_token_is_masked_in_every_form` `vyron-forge::no_fault_shows_the_token` `vyron-ui::a_token_goes_to_the_keychain_and_nowhere_else` |
| M-29 | Vous publiez un secret sans le voir | Il est montré avant l'envoi, même si un commit suivant l'enlève | `vyron-ui::a_secret_and_a_private_file_are_told_before_they_leave` `vyron-ui::a_secret_a_later_commit_removes_is_told_too` |
| M-30 | Votre code dépend d'un serveur de VYRON pour s'ouvrir | L'application de bureau n'en contient aucun | `vyron-core::the_desktop_never_holds_a_server` |

## Ce que VYRON ajoute à une demande à l'IA

| N° | La menace | Ce qui l'empêche | Les tests |
|---|---|---|---|
| M-31 | Un extrait que VYRON ajoute à votre demande vient d'un fichier privé, ou part sans que vous le sachiez | Un fichier privé n'en donne aucun ; chaque extrait est dans une liste, avec sa raison ; ses secrets sont masqués | `vyron-agent::a_private_file_gives_no_definition` `vyron-ui::a_change_takes_with_it_what_its_lines_use` `vyron-ui::a_change_knows_the_problems_and_the_memory_of_its_lines` `vyron-ui::a_question_takes_with_it_what_the_lines_joined_use` `vyron-agent::what_the_selection_uses_goes_with_the_request` `vyron-ui::a_suggestion_takes_with_it_what_the_lines_before_it_use` |
| M-32 | Une conversation gardée sur le disque contient une clé, ou ce que l'IA a lu dans un fichier privé | Les secrets reconnus sont masqués avant d'écrire ; une réponse qui suit un fichier privé n'est pas gardée, ni le texte d'aucun fichier ; vous seul pouvez lire le dossier ; une nouvelle conversation efface la précédente | `vyron-panels::neither_a_secret_nor_what_a_private_file_gave_is_kept` `vyron-panels::a_conversation_comes_back_as_it_was_said` `vyron-ui::each_project_has_its_conversation_until_a_new_one` `vyron-ui::turned_off_no_conversation_is_kept` |
| M-33 | L'agent dépasse ce que vous lui avez confié : il écrit au lieu de conseiller, ou hors des dossiers donnés | Son niveau ne peut que retirer des droits à la règle ; ce qui écrit et ce qui lance refusent, quoi que dise le modèle et quoi que vous acceptiez ; un lien n'ouvre rien | `vyron-platform-core::a_level_only_takes_away` `vyron-platform-core::each_level_keeps_its_promise` `vyron-agent::a_mission_that_advises_changes_nothing` `vyron-agent::a_mission_that_proposes_leaves_the_disk_alone` `vyron-agent::a_mission_that_acts_stays_in_its_folders` `vyron-agent::a_link_does_not_widen_the_folders_given` `vyron-settings::the_folders_given_to_the_agent_are_not_widened` |
| M-34 | Vous croyez l'agent à l'écart, dans une copie, et il change votre projet avant que vous ayez relu | Il ne reçoit que le chemin de la copie, et ses outils ne sortent pas d'elle ; sans copie possible, il ne commence pas ; une version que vous avez changée entre-temps est gardée | `vyron-agent::a_mission_in_a_copy_leaves_the_project_as_it_is` `vyron-agent::without_a_copy_nothing_starts` `vyron-agent::a_private_file_is_not_in_the_copy` `vyron-agent::a_file_changed_meanwhile_stays_as_the_person_left_it` `vyron-agent::what_is_out_of_the_folders_stays_in_the_copy` `vyron-ui::a_mission_in_a_copy_changes_the_project_only_once_accepted` |
| M-35 | Une commande que l'agent lance dans la copie lit une clé, écrit ailleurs ou envoie vos fichiers | Sous Linux et macOS, un mur tenu par le noyau : elle ne lit et n'écrit que dans la copie, et n'a Internet qu'avec votre accord ; s'il ne peut pas être posé, elle n'est pas lancée ; VYRON ne lance pas Git dans la copie. Ailleurs, chaque commande vous est demandée | `vyron-sandbox::nothing_leaves_the_wall` `vyron-sandbox::what_it_starts_is_behind_it_too` `vyron-sandbox::a_wall_that_cannot_be_put_up_runs_nothing` `vyron-sandbox::the_network_is_given_only_when_asked` `vyron-agent::its_commands_stay_in_the_copy` `vyron-agent::the_network_is_asked_of_the_person` `vyron-agent::git_does_not_follow_what_a_command_wrote` |
| M-36 | Un fichier `.http` reçu avec un projet envoie un de vos fichiers, une clé par exemple, à un autre serveur | Un fichier privé ou extérieur au projet vous est nommé, avec sa destination, avant d'être lu ; les environnements d'un lien qui sort du projet sont ignorés | `vyron-ui::a_file_of_the_person_is_asked_about_before_it_is_sent` `vyron-panels::a_file_is_named_before_it_is_read` `vyron-panels::what_is_not_a_file_of_the_project_is_not_read_as_one` |
| M-37 | Ce que l'agent a fait est effacé ou réécrit sans que vous le voyiez, ou le journal garde un secret | Chaque ligne du journal de l'IA porte un sceau lié à la précédente, et sa fin est notée à part ; vous seul l'effacez, et cela s'y inscrit ; les secrets reconnus sont masqués, et ce que contient un fichier n'y est pas | `vyron-tools::a_line_changed_afterwards_is_said` `vyron-tools::it_is_erased_after_a_yes_only` `vyron-ui::a_mission_is_written_from_its_request_to_what_is_undone` `vyron-ui::what_is_accepted_and_refused_of_a_proposal_is_written` `vyron-panels::what_a_file_holds_is_not_written` `vyron-panels::the_command_is_written_and_not_only_the_words_of_the_agent` |
| M-38 | L'adresse d'un projet distant, ou un réglage de `ssh`, lance une commande ou prête vos clés à l'autre machine | Un nom que `ssh` prendrait pour une option est refusé, et la machine vient après `--` ; ni votre agent de clés, ni votre écran, ni un port ne lui sont ouverts, quoi que disent les réglages | `vyron-ssh::a_name_is_never_a_command` `vyron-ssh::nothing_of_this_computer_is_lent` `vyron-ssh::the_settings_start_nothing_here_nor_there` |
| M-39 | Un serveur distant ment : il remplit la mémoire, ne répond jamais, ou donne un nom de fichier qui mène ailleurs | Taille, nombre de noms et attente sont bornés ; un nom qui est un chemin est refusé ; un serveur qui ment n'est plus écouté. Une machine inconnue ou dont la clé a changé n'est pas contactée | `vyron-ssh::a_server_that_lies_or_never_ends_is_left` `vyron-ssh::a_server_that_says_nothing_is_left_in_time` `vyron-ssh::each_refusal_has_its_reason` |
| M-40 | Une autre machine donne à un fichier un nom qui le ferait écrire ailleurs ici, ou un lien qui mène à un fichier hors du dossier ouvert ; ou bien sa version efface la vôtre | Seul un nom simple devient un fichier ; il s'écrit par la porte, dans la copie. Aucun lien n'est créé, et celui qui sort du dossier n'est pas suivi. Un fichier que vous avez changé ici n'est jamais remplacé | `vyron-ssh::a_name_from_the_server_never_leaves_the_copy` `vyron-ssh::a_link_is_read_as_its_file_and_only_inside` `vyron-ssh::what_was_changed_here_is_never_written_over` |
| M-41 | Un enregistrement sur une autre machine efface le travail de quelqu'un, laisse un fichier à moitié écrit, ou suit un lien vers un fichier hors du dossier | Le fichier est écrit à côté, puis mis à sa place d'un coup ; ce qu'il y a là-bas est relu et comparé juste avant. S'il a changé, ou si un lien sort du dossier, rien n'est écrit sans votre accord. Le texte attend ici tant qu'il n'est pas arrivé | `vyron-ssh::a_cut_at_any_step_leaves_a_whole_file_and_loses_nothing` `vyron-ssh::the_work_of_somebody_else_is_not_written_over` `vyron-ssh::what_is_written_there_during_a_send_stays` `vyron-ssh::a_link_there_is_not_written_through` |

## Ce que VYRON n'empêche pas

- **Ce que vous approuvez.** Un dossier approuvé lance ses programmes, une commande acceptée fait ce qu'elle dit. VYRON montre et demande ; il ne juge pas à votre place.
- **Un programme déjà sur votre ordinateur**, avec vos droits. Il peut lire ce que vous lisez, l'historique, les copies, les conversations et le journal de l'IA compris, et [refaire ce journal en entier](../architecture/storage-architecture.md#une-modification-se-voit). Le trousseau du système est la seule barrière.
- **Un agent externe hors de sa copie.** C'est un programme ordinaire, avec vos droits : il peut lire et écrire ailleurs, et se servir du réseau. Une phrase le dit avant de commencer.
- **Une commande que vous autorisez à l'agent de VYRON, sous macOS, sous Windows ou sur un Linux d'avant 6.2.** Même dans la copie, elle peut agir ailleurs. [Le mur](sandboxing.md) y vient avec P2-11 et P2-12.
- **Un secret que rien ne fait reconnaître.** VYRON connaît des formes de clés, des noms de variables et des fichiers. Un mot de passe seul au milieu d'une phrase peut passer.
- **Le modèle lui-même.** Ce qui lui est envoyé suit les règles de son fournisseur. Avec un modèle sur votre ordinateur, rien ne part.
- **La première installation.** Les paquets ne sont pas encore signés pour Windows et macOS, qui affichent leur avertissement. Les mises à jour, elles, sont vérifiées.
