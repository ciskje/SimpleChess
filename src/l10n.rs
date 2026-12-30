//! EFIGS UI strings (AGENTS.md §Languages): every user-visible string in
//! English, Français, Italiano, Deutsch, Español. Table rows are
//! `[en, fr, it, de, es]`; English is the fallback. Language names in
//! menus are autonyms and never translated. This table is the ONLY
//! place in the tree where non-English prose may appear as data.

pub const CODES: [&str; 5] = ["en", "fr", "it", "de", "es"];
pub const AUTONYMS: [&str; 5] = ["English", "Français", "Italiano", "Deutsch", "Español"];

fn row(key: &str) -> Option<[&'static str; 5]> {
    Some(match key {
        "app.new_game" => [
            "New game",
            "Nouvelle partie",
            "Nuova partita",
            "Neues Spiel",
            "Nueva partida",
        ],
        "app.undo" => ["Undo", "Annuler", "Annulla", "Rückgängig", "Deshacer"],
        "app.flip" => [
            "Flip board",
            "Inverser l'échiquier",
            "Inverti scacchiera",
            "Brett drehen",
            "Girar tablero",
        ],
        "app.turn" => ["Turn", "Trait aux", "Turno", "Zug", "Turno"],
        "app.white" => ["White", "Blancs", "Bianchi", "Weiß", "Blancas"],
        "app.black" => ["Black", "Noirs", "Neri", "Schwarz", "Negras"],
        "app.human" => ["Human", "Humain", "Umano", "Mensch", "Humano"],
        "app.check" => ["Check!", "Échec !", "Scacco!", "Schach!", "¡Jaque!"],
        "app.checkmate" => [
            "Checkmate — {0} wins",
            "Échec et mat — {0} gagne",
            "Scacco matto — vincono i {0}",
            "Schachmatt — {0} gewinnt",
            "Jaque mate — ganan {0}",
        ],
        "app.stalemate" => ["Stalemate", "Pat", "Stallo", "Patt", "Ahogado"],
        "app.draw" => ["Draw", "Nulle", "Patta", "Unentschieden", "Tablas"],
        "app.engines" => ["Engines", "Moteurs", "Motori", "Engines", "Motores"],
        "app.multicore" => ["Multi-core", "Multi-cœur", "Multi-core", "Mehrkern", "Multinúcleo"],
        "app.auto" => ["Auto", "Auto", "Auto", "Auto", "Auto"],
        "app.language" => ["Language", "Langue", "Lingua", "Sprache", "Lenguaje"],
        "app.mode_vs" => [
            "Against engine",
            "Contre le moteur",
            "Contro il motore",
            "Gegen die Engine",
            "Contra el motor",
        ],
        "app.mode_match" => [
            "Engine vs engine",
            "Moteur contre moteur",
            "Motore vs motore",
            "Engine gegen Engine",
            "Motor contra motor",
        ],
        "app.mode_tournament" => [
            "Tournament",
            "Tournoi",
            "Torneo",
            "Turnier",
            "Torneo",
        ],
        "app.mode_analysis" => ["Analysis", "Analyse", "Analisi", "Analyse", "Análisis"],
        "app.mode_two" => [
            "Two players",
            "Deux joueurs",
            "Due giocatori",
            "Zwei Spieler",
            "Dos jugadores",
        ],
        "app.opponent_engine" => [
            "Opponent engine",
            "Moteur adverse",
            "Motore avversario",
            "Gegner-Engine",
            "Motor rival",
        ],
        "app.white_engine" => [
            "White engine",
            "Moteur des Blancs",
            "Motore dei Bianchi",
            "Weiße Engine",
            "Motor de las blancas",
        ],
        "app.black_engine" => [
            "Black engine",
            "Moteur des Noirs",
            "Motore dei Neri",
            "Schwarze Engine",
            "Motor de las negras",
        ],
        "app.analysis_engine" => [
            "Analysis engine",
            "Moteur d\"analyse",
            "Motore di analisi",
            "Analyse-Engine",
            "Motor de análisis",
        ],
        "app.hint" => ["Hint", "Indice", "Suggerimento", "Tipp", "Sugerencia"],
        "app.play" => ["Play", "Lecture", "Riproduci", "Abspielen", "Reproducir"],
        "app.pause" => ["Pause", "Pause", "Pausa", "Pause", "Pausa"],
        "app.games" => ["Games", "Parties", "Partite", "Partien", "Partidas"],
        "app.budget" => ["Budget", "Budget", "Budget", "Budget", "Presupuesto"],
        "app.budget_depth" => ["Depth", "Profondeur", "Profondità", "Tiefe", "Profundidad"],
        "app.budget_time" => ["Time", "Temps", "Tempo", "Zeit", "Tiempo"],
        "app.speed" => ["Speed", "Vitesse", "Velocità", "Tempo", "Velocidad"],
        "app.speed_instant" => [
            "Instant",
            "Instantané",
            "Istantaneo",
            "Sofort",
            "Instantáneo",
        ],
        "app.speed_watch" => ["Watch", "Regarder", "Guardare", "Ansehen", "Mirar"],
        "app.speed_calm" => ["Calm", "Calme", "Calmo", "Ruhig", "Lento"],
        "app.standings" => [
            "Standings",
            "Classement",
            "Classifica",
            "Tabelle",
            "Clasificación",
        ],
        "app.score_chart" => [
            "Score by game",
            "Score par partie",
            "Punteggio per partita",
            "Punktestand pro Partie",
            "Puntuación por partida",
        ],
        "app.eval_chart" => [
            "Evaluation (centipawns)",
            "Évaluation (centipièces)",
            "Valutazione (centipedoni)",
            "Bewertung (Centibauern)",
            "Evaluación (centipeones)",
        ],
        "app.match_progress" => [
            "Game {0} of {1}",
            "Partie {0} sur {1}",
            "Partita {0} di {1}",
            "Partie {0} von {1}",
            "Partida {0} de {1}",
        ],
        "app.depth_label" => ["Depth", "Profondeur", "Profondità", "Tiefe", "Profundidad"],
        "app.score" => ["Score", "Score", "Punteggio", "Wertung", "Puntuación"],
        "app.engine" => ["Engine", "Moteur", "Motore", "Engine", "Motor"],
        "app.opening" => ["Opening", "Ouverture", "Apertura", "Eröffnung", "Apertura"],
        "menu.file" => ["File", "Fichier", "File", "Datei", "Archivo"],
        "menu.game" => ["Game", "Partie", "Partita", "Spiel", "Partida"],
        "menu.view" => ["View", "Affichage", "Visualizza", "Ansicht", "Vista"],
        "menu.help" => ["Help", "Aide", "Aiuto", "Hilfe", "Ayuda"],
        "file.new_white" => [
            "New game as White",
            "Nouvelle partie (Blancs)",
            "Nuova partita (Bianchi)",
            "Neues Spiel (Weiß)",
            "Nueva partida (Blancas)",
        ],
        "file.new_black" => [
            "New game as Black",
            "Nouvelle partie (Noirs)",
            "Nuova partita (Neri)",
            "Neues Spiel (Schwarz)",
            "Nueva partida (Negras)",
        ],
        "file.new_random" => [
            "New game (random color)",
            "Nouvelle partie (couleur aléatoire)",
            "Nuova partita (colore casuale)",
            "Neues Spiel (zufällige Farbe)",
            "Nueva partida (color aleatorio)",
        ],
        "file.load_fen" => [
            "Load position…",
            "Charger la position…",
            "Carica posizione…",
            "Position laden…",
            "Cargar posición…",
        ],
        "file.copy_fen" => [
            "Copy FEN",
            "Copier le FEN",
            "Copia FEN",
            "FEN kopieren",
            "Copiar FEN",
        ],
        "file.export_pgn" => ["PGN…", "PGN…", "PGN…", "PGN…", "PGN…"],
        "file.exit" => ["Exit", "Quitter", "Esci", "Beenden", "Salir"],
        "view.auto_analysis" => [
            "Automatic analysis",
            "Analyse automatique",
            "Analisi automatica",
            "Automatische Analyse",
            "Análisis automático",
        ],
        "view.coach" => ["Coach", "Entraîneur", "Allenatore", "Trainer", "Entrenador"],
        "view.visual_hints" => [
            "Visual hints",
            "Indices visuels",
            "Suggerimenti visivi",
            "Visuelle Hinweise",
            "Sugerencias visuales",
        ],
        "view.move_colors" => [
            "Destination colors",
            "Couleurs de destination",
            "Colori delle destinazioni",
            "Zielfeld-Farben",
            "Colores de destino",
        ],
        "view.board_3d" => [
            "3D board",
            "Échiquier 3D",
            "Scacchiera 3D",
            "3D-Brett",
            "Tablero 3D",
        ],
        "view.board_3d_shadows" => [
            "Shadows",
            "Ombres",
            "Ombre",
            "Schatten",
            "Sombras",
        ],
        "view.board_3d_reflections" => [
            "Reflections",
            "Reflets",
            "Riflessi",
            "Reflexionen",
            "Reflejos",
        ],
        "view.board_3d_renderer" => [
            "3D renderer",
            "Rendu 3D",
            "Renderer 3D",
            "3D-Renderer",
            "Renderizador 3D",
        ],
        // "GPU"/"CPU" are acronyms kept identical in every
        // language (autonyms, like the language names).
        "renderer.gpu" => ["GPU", "GPU", "GPU", "GPU", "GPU"],
        "renderer.cpu" => ["CPU", "CPU", "CPU", "CPU", "CPU"],
        "help.about" => ["About…", "À propos…", "Informazioni…", "Info…", "Acerca de…"],
        "help.show_log" => [
            "Show log / diagnostics…",
            "Afficher le journal / diagnostics…",
            "Mostra log / diagnostica…",
            "Log / Diagnose anzeigen…",
            "Mostrar registro / diagnóstico…",
        ],
        "app.load_position" => ["Load", "Charger", "Carica", "Laden", "Cargar"],
        "app.system_default" => [
            "System default",
            "Système (défaut)",
            "Sistema (predefinito)",
            "System (Standard)",
            "Sistema (predeterminado)",
        ],
        "app.theme" => ["Theme", "Thème", "Tema", "Design", "Tema"],
        "app.theme_system" => ["System", "Système", "Sistema", "System", "Sistema"],
        "app.theme_light" => ["Light", "Clair", "Chiaro", "Hell", "Claro"],
        "app.theme_dark" => ["Dark", "Sombre", "Scuro", "Dunkel", "Oscuro"],
        "dialog.close" => ["Close", "Fermer", "Chiudi", "Schließen", "Cerrar"],
        "dialog.copy" => ["Copy", "Copier", "Copia", "Kopieren", "Copiar"],
        "dialog.about_commands" => [
            "Click a piece, then a highlighted square (or drag it) to move.\nShortcuts: F1 About · Cmd/Ctrl+N New game · Cmd/Ctrl+O Load FEN · Cmd/Ctrl+S Export PGN · Cmd/Ctrl+Z Undo\nDestination colors (View menu): green = safe move, yellow = piece could be captured there, red = illegal (check or pin).",
            "Cliquez une pièce, puis une case surlignée (ou glissez-la) pour jouer.\nRaccourcis : F1 À propos · Cmd/Ctrl+N Nouvelle partie · Cmd/Ctrl+O Charger FEN · Cmd/Ctrl+S Exporter PGN · Cmd/Ctrl+Z Annuler\nCouleurs de destination (menu Affichage) : vert = coup sûr, jaune = pièce pourrait être prise là, rouge = coup illégal (échec ou clouage).",
            "Clicca un pezzo, poi una casa evidenziata (o trascinalo) per muovere.\nScorciatoie: F1 Informazioni · Cmd/Ctrl+N Nuova partita · Cmd/Ctrl+O Carica FEN · Cmd/Ctrl+S Esporta PGN · Cmd/Ctrl+Z Annulla\nColori destinazione (menu Visualizza): verde = mossa sicura, giallo = pezzo rischia di essere preso lì, rosso = mossa illegale (scacco o inchiodatura).",
            "Klicke eine Figur, dann auf ein markiertes Feld (oder ziehe sie), um zu ziehen.\nTastenkürzel: F1 Info · Cmd/Ctrl+N Neues Spiel · Cmd/Ctrl+O FEN laden · Cmd/Ctrl+S PGN exportieren · Cmd/Ctrl+Z Rückgängig\nZielfeld-Farben (Ansicht-Menü): Grün = sicherer Zug, Gelb = Figur dort schlagbar, Rot = unzulässig (Schach oder Fesselung).",
            "Haz clic en una pieza y luego en una casilla destacada (o arrástrala) para mover.\nAtajos: F1 Acerca de · Cmd/Ctrl+N Nueva partida · Cmd/Ctrl+O Cargar FEN · Cmd/Ctrl+S Exportar PGN · Cmd/Ctrl+Z Deshacer\nColores de destino (menú Ver): verde = jugada segura, amarillo = pieza podría ser capturada ahí, rojo = jugada ilegal (jaque o clavada).",
        ],
        "about.tagline" => [
            "Offline chess arena for comparing AI-written engines.",
            "Arène d'échecs hors ligne pour comparer des moteurs écrits par des IA.",
            "Arena di scacchi offline per confrontare motori scritti da AI.",
            "Offline-Schacharena zum Vergleich von KI-geschriebenen Engines.",
            "Arena de ajedrez sin conexión para comparar motores escritos por IA.",
        ],
        "about.version" => [
            "Build {0} · GPL-3.0-only · 100% offline · Rust + Slint + shakmaty",
            "Build {0} · GPL-3.0-only · 100 % hors ligne · Rust + Slint + shakmaty",
            "Build {0} · GPL-3.0-only · 100% offline · Rust + Slint + shakmaty",
            "Build {0} · GPL-3.0-only · 100 % offline · Rust + Slint + shakmaty",
            "Build {0} · GPL-3.0-only · 100 % sin conexión · Rust + Slint + shakmaty",
        ],
        "about.controls" => ["Controls", "Commandes", "Comandi", "Steuerung", "Controles"],
        "about.singlecore" => ["Single-core", "Mono-cœur", "Single-core", "Single-Core", "Un solo núcleo"],
        "dialog.error_title" => ["Error", "Erreur", "Errore", "Fehler", "Error"],
        "dialog.focus_fen" => [
            "Edit FEN",
            "Modifier le FEN",
            "Modifica FEN",
            "FEN bearbeiten",
            "Editar FEN",
        ],
        "error.fen_invalid" => [
            "Invalid position (FEN)",
            "Position invalide (FEN)",
            "Posizione non valida (FEN)",
            "Ungültige Position (FEN)",
            "Posición no válida (FEN)",
        ],
        "error.fen_hint" => [
            "Check the FEN text for typos, then load again — or keep playing the current position.",
            "Vérifiez le texte FEN, puis rechargez — ou continuez la partie en cours.",
            "Controlla il testo FEN e ricarica, oppure continua la partita attuale.",
            "Prüfen Sie den FEN-Text und laden Sie erneut — oder spielen Sie die aktuelle Partie weiter.",
            "Revisa el texto FEN y vuelve a cargarlo, o sigue la partida actual.",
        ],
        "error.engine_failed" => [
            "Engine error",
            "Erreur du moteur",
            "Errore del motore",
            "Engine-Fehler",
            "Error del motor",
        ],
        "error.engine_hint" => [
            "The engine could not continue with this position. Reset to the starting position, or open the log for details.",
            "Le moteur n'a pas pu continuer avec cette position. Réinitialisez la position de départ, ou ouvrez le journal.",
            "Il motore non ha potuto continuare con questa posizione. Ripristina la posizione iniziale o apri il log.",
            "Die Engine konnte mit dieser Position nicht fortfahren. Setzen Sie die Ausgangsstellung zurück oder öffnen Sie das Log.",
            "El motor no pudo continuar con esta posición. Restablece la posición inicial o abre el registro.",
        ],
        "app.history" => ["Moves", "Coups joués", "Mosse giocate", "Züge", "Jugadas"],
        "tip.new_game" => ["Start a new game", "Nouvelle partie", "Nuova partita", "Neues Spiel", "Partida nueva"],
        "tip.multicore" => [
            "List multi-core engines in the engine selectors; uncheck for single-core engines",
            "Lister les moteurs multi-cœur dans les sélecteurs ; décocher pour les moteurs mono-cœur",
            "Elenca i motori multi-core nei selettori; deseleziona per i motori single-core",
            "Mehrkern-Engines in den Engine-Auswahlen anzeigen; abwählen für Single-Core-Engines",
            "Listar motores multinúcleo en los selectores; desmarcar para motores de un solo núcleo",
        ],
        "tip.undo" => ["Undo the last move(s)", "Annuler le dernier coup", "Annulla l'ultima mossa", "Letzten Zug rückgängig machen", "Deshacer la última jugada"],
        "tip.flip" => ["Flip the board", "Retourner l'échiquier", "Capovolgi la scacchiera", "Brett drehen", "Girar el tablero"],
        "tip.hint" => ["Suggest the best move", "Suggérer le meilleur coup", "Suggerisci la mossa migliore", "Besten Zug vorschlagen", "Sugerir la mejor jugada"],
        "tip.play" => [
            "Resume a paused game, continue the current position with the engines in Engine vs engine, or start a new game or series",
            "Reprendre une partie en pause, continuer la position actuelle avec les moteurs en Moteur contre moteur, ou lancer une nouvelle partie ou série",
            "Riprendi una partita in pausa, continua la posizione attuale con i motori in Motore vs motore, o avvia una nuova partita o serie",
            "Ein pausiertes Spiel fortsetzen, die aktuelle Stellung in Engine gegen Engine mit den Engines weiterspielen oder ein neues Spiel bzw. eine neue Serie starten",
            "Reanudar una partida en pausa, continuar la posición actual con los motores en Motor contra motor o iniciar una nueva partida o serie",
        ],
        "tip.pause" => ["Pause the match", "Mettre le match en pause", "Metti in pausa il match", "Match pausieren", "Pausar el partido"],
        "tip.resume" => ["Resume the match", "Reprendre le match", "Riprendi il match", "Match fortsetzen", "Reanudar el partido"],
        "tip.history_back" => ["Previous move", "Coup précédent", "Mossa precedente", "Vorheriger Zug", "Jugada anterior"],
        "tip.history_forward" => ["Next move", "Coup suivant", "Mossa successiva", "Nächster Zug", "Jugada siguiente"],
        "tip.opening_end" => ["Jump to the end of the opening", "Aller à la fin de l'ouverture", "Vai alla fine dell'apertura", "Zum Ende der Eröffnung springen", "Ir al final de la apertura"],
        "tip.random_opening" => ["Play a random opening line", "Jouer une ouverture aléatoire", "Gioca un'apertura casuale", "Zufällige Eröffnung spielen", "Jugar una apertura aleatoria"],
        "tip.board_3d" => [
            "Show the board in 3D: drag to orbit the camera, mouse wheel to zoom, click a square to select or move",
            "Afficher l'échiquier en 3D : faites glisser pour orbiter autour de la caméra, molette pour zoomer, cliquez sur une case pour sélectionner ou déplacer",
            "Mostra la scacchiera in 3D: trascina per orbitare attorno alla fotocamera, rotella del mouse per lo zoom, clicca una casa per selezionare o muovere",
            "Das Brett in 3D anzeigen: Ziehen dreht die Kamera, Mausrad zoomt, Klick auf ein Feld wählt aus oder zieht",
            "Mostrar el tablero en 3D: arrastra para orbitar la cámara, rueda del ratón para acercar, haz clic en una casilla para seleccionar o mover",
        ],
        "tip.board_3d_shadows" => [
            "Show dynamic shadows cast by the pieces on the 3D board",
            "Afficher les ombres dynamiques projetées par les pièces sur l'échiquier 3D",
            "Mostra le ombre dinamiche proiettate dai pezzi sulla scacchiera 3D",
            "Dynamische Schatten der Figuren auf dem 3D-Brett anzeigen",
            "Mostrar las sombras dinámicas que proyectan las piezas en el tablero 3D",
        ],
        "tip.board_3d_reflections" => [
            "Show planar reflections of the pieces on the 3D board",
            "Afficher les reflets planaires des pièces sur l'échiquier 3D",
            "Mostra i riflessi planari dei pezzi sulla scacchiera 3D",
            "Planare Reflexionen der Figuren auf dem 3D-Brett anzeigen",
            "Mostrar los reflejos planares de las piezas en el tablero 3D",
        ],
        "tip.board_3d_renderer" => [
            "Choose the 3D board backend: Auto (GPU when available), GPU, or CPU (software)",
            "Choisir le moteur de rendu 3D : Auto (GPU si disponible), GPU ou CPU (logiciel)",
            "Scegli il motore di rendering 3D: Auto (GPU se disponibile), GPU o CPU (software)",
            "3D-Rendering wählen: Auto (GPU wenn verfügbar), GPU oder CPU (Software)",
            "Elige el motor de renderizado 3D: Auto (GPU cuando esté disponible), GPU o CPU (software)",
        ],
        "app.thinking" => [
            "Engine thinking",
            "Réflexion du moteur",
            "Il motore pensa",
            "Engine denkt nach",
            "El motor piensa",
        ],
        "app.nodes" => ["Nodes", "Nœuds", "Nodi", "Knoten", "Nodos"],
        "app.elapsed" => ["Elapsed", "Écoulé", "Trascorso", "Vergangen", "Transcurrido"],
        "app.best" => ["Best", "Meilleur", "Migliore", "Beste", "Mejor"],
        "app.pv" => ["PV", "PV", "PV", "PV", "PV"],
        "app.none" => ["(none)", "(aucun)", "(nessuna)", "(keine)", "(ninguno)"],
        "menu.save_game" => [
            "Save game…",
            "Enregistrer la partie…",
            "Salva partita…",
            "Spiel speichern…",
            "Guardar partida…",
        ],
        "menu.load_game" => [
            "Load game…",
            "Charger la partie…",
            "Carica partita…",
            "Spiel laden…",
            "Cargar partida…",
        ],
        "dialog.game_files" => [
            "Game files",
            "Fichiers de partie",
            "File di partita",
            "Spieldateien",
            "Archivos de partida",
        ],
        "dialog.save" => ["Save", "Enregistrer", "Salva", "Speichern", "Guardar"],
        "dialog.delete" => ["Delete", "Supprimer", "Elimina", "Löschen", "Eliminar"],
        "dialog.file_name" => [
            "File name",
            "Nom du fichier",
            "Nome file",
            "Dateiname",
            "Nombre de archivo",
        ],
        "error.save_invalid" => [
            "Invalid saved game",
            "Partie enregistrée invalide",
            "Partita salvata non valida",
            "Ungültiges gespeichertes Spiel",
            "Partida guardada no válida",
        ],
        "error.save_hint" => [
            "The file may be damaged or from another version. Delete it and save the current game again.",
            "Le fichier est peut-être endommagé ou d'une autre version. Supprimez-le et enregistrez à nouveau la partie en cours.",
            "Il file potrebbe essere danneggiato o di un'altra versione. Eliminalo e salva di nuovo la partita attuale.",
            "Die Datei ist vielleicht beschädigt oder aus einer anderen Version. Löschen Sie sie und speichern Sie das aktuelle Spiel erneut.",
            "El archivo puede estar dañado o ser de otra versión. Elimínalo y guarda de nuevo la partida actual.",
        ],
        "error.save_failed" => [
            "Could not save game",
            "Impossible d'enregistrer la partie",
            "Impossibile salvare la partita",
            "Spiel konnte nicht gespeichert werden",
            "No se pudo guardar la partida",
        ],
        "error.save_io_hint" => [
            "Check the available disk space and the data directory permissions, then try again.",
            "Vérifiez l'espace disque disponible et les permissions du dossier de données, puis réessayez.",
            "Controlla lo spazio libero su disco e i permessi della cartella dati, poi riprova.",
            "Prüfen Sie den freien Speicherplatz und die Rechte des Datenverzeichnisses und versuchen Sie es erneut.",
            "Revisa el espacio libre en disco y los permisos de la carpeta de datos, y vuelve a intentarlo.",
        ],
        "error.illegal_move" => [
            "Illegal move by engine",
            "Coup illégal du moteur",
            "Mossa illegale del motore",
            "Ungültiger Zug der Engine",
            "Jugada ilegal del motor",
        ],
        "error.illegal_move_message" => [
            "{0} played illegal move '{1}'",
            "{0} a joué un coup illégal '{1}'",
            "{0} ha giocato la mossa illegale '{1}'",
            "{0} spielte den ungültigen Zug '{1}'",
            "{0} jugó la jugada ilegal '{1}'",
        ],
        "error.illegal_hint" => [
            "The game is lost by forfeit. The details are in the log.",
            "La partie est perdue par forfait. Les détails sont dans le journal.",
            "La partita è persa per abbandono. I dettagli sono nel log.",
            "Die Partie ist durch Aufgabe verloren. Details stehen im Log.",
            "La partida se pierde por abandono. Los detalles están en el registro.",
        ],
        "dialog.overwrite" => [
            "Overwrite this saved game?",
            "Écraser cette partie enregistrée ?",
            "Sovrascrivere questa partita salvata?",
            "Dieses gespeicherte Spiel überschreiben?",
            "¿Sobrescribir esta partida guardada?",
        ],
        "dialog.overwrite_confirm" => [
            "Overwrite",
            "Écraser",
            "Sovrascrivi",
            "Überschreiben",
            "Sobrescribir",
        ],
        "error.port_hint" => [
            "Another SimpleChess window may already be running, or the port is taken. Close the other window or restart with --port off / another port.",
            "Une autre fenêtre SimpleChess est peut-être déjà ouverte, ou le port est occupé. Fermez l'autre fenêtre ou redémarrez avec --port off / un autre port.",
            "Un'altra finestra SimpleChess potrebbe essere già aperta, o la porta è occupata. Chiudi l'altra finestra o riavvia con --port off / un'altra porta.",
            "Ein anderes SimpleChess-Fenster läuft möglicherweise bereits, oder der Port ist belegt. Schließen Sie das andere Fenster oder starten Sie mit --port off / einem anderen Port neu.",
            "Puede que ya haya otra ventana de SimpleChess abierta, o el puerto está ocupado. Cierra la otra ventana o reinicia con --port off / otro puerto.",
        ],
        "coach.best" => ["Best move.", "Meilleur coup.", "Mossa migliore.", "Bester Zug.", "Mejor jugada."],
        "coach.good" => ["Good move.", "Bon coup.", "Buona mossa.", "Guter Zug.", "Buena jugada."],
        "coach.inaccuracy" => [
            "Inaccuracy ({0}) — best was {1}.",
            "Imprécision ({0}) — le meilleur était {1}.",
            "Imprecisione ({0}) — la migliore era {1}.",
            "Ungenauigkeit ({0}) — am besten war {1}.",
            "Imprecisión ({0}) — la mejor era {1}.",
        ],
        "coach.mistake" => [
            "Mistake ({0}) — best was {1}.",
            "Erreur ({0}) — le meilleur était {1}.",
            "Errore ({0}) — la migliore era {1}.",
            "Fehler ({0}) — am besten war {1}.",
            "Error ({0}) — la mejor era {1}.",
        ],
        "coach.blunder" => [
            "Blunder ({0}) — best was {1}.",
            "Gaffe ({0}) — le meilleur était {1}.",
            "Blunder ({0}) — la migliore era {1}.",
            "Grober Fehler ({0}) — am besten war {1}.",
            "Error grave ({0}) — la mejor era {1}.",
        ],
        "coach.capture" => [
            "You capture a {0}.",
            "Vous capturez un {0}.",
            "Catturi un {0}.",
            "Du schlägst einen {0}.",
            "Capturas un {0}.",
        ],
        "coach.check_fact" => [
            "You give check.",
            "Vous donnez échec.",
            "Dai scacco.",
            "Du gibst Schach.",
            "Das jaque.",
        ],
        "piece.pawn" => ["pawn", "pion", "pedone", "Bauer", "peón"],
        "piece.knight" => ["knight", "cavalier", "cavallo", "Springer", "caballo"],
        "piece.bishop" => ["bishop", "fou", "alfiere", "Läufer", "alfil"],
        "piece.rook" => ["rook", "tour", "torre", "Turm", "torre"],
        "piece.queen" => ["queen", "dame", "donna", "Dame", "dama"],
        "app.material" => ["Material", "Matériel", "Materiale", "Material", "Material"],
        "opening.kings_pawn" => [
            "King's Pawn Opening",
            "Ouverture du pion du roi",
            "Apertura di Re",
            "Königsbauern-Eröffnung",
            "Apertura de peón de rey",
        ],
        "opening.ruy_lopez" => ["Ruy López", "Ruy López", "Ruy López", "Ruy López", "Ruy López"],
        "opening.italian" => [
            "Italian Game",
            "Partie italienne",
            "Partita Italiana",
            "Italienische Partie",
            "Partida italiana",
        ],
        "opening.giuoco_piano" => ["Giuoco Piano", "Giuoco Piano", "Giuoco Piano", "Giuoco Piano", "Giuoco Piano"],
        "opening.kings_gambit" => [
            "King's Gambit",
            "Gambit du roi",
            "Gambetto di Re",
            "Königsgambit",
            "Gambito de rey",
        ],
        "opening.sicilian" => [
            "Sicilian Defence",
            "Défense sicilienne",
            "Difesa Siciliana",
            "Sizilianische Verteidigung",
            "Defensa siciliana",
        ],
        "opening.sicilian_najdorf" => [
            "Sicilian, Najdorf Variation",
            "Sicilienne Najdorf",
            "Siciliana Najdorf",
            "Sizilianisch Najdorf",
            "Siciliana Najdorf",
        ],
        "opening.french" => [
            "French Defence",
            "Défense française",
            "Difesa Francese",
            "Französische Verteidigung",
            "Defensa francesa",
        ],
        "opening.caro_kann" => ["Caro-Kann", "Caro-Kann", "Caro-Kann", "Caro-Kann", "Caro-Kann"],
        "opening.scandinavian" => [
            "Scandinavian Defence",
            "Défense scandinave",
            "Difesa Scandinava",
            "Skandinavische Verteidigung",
            "Defensa escandinava",
        ],
        "opening.modern" => [
            "Modern Defence",
            "Défense moderne",
            "Difesa Moderna",
            "Moderne Verteidigung",
            "Defensa moderna",
        ],
        "opening.queens_gambit" => [
            "Queen's Gambit",
            "Gambit de la dame",
            "Gambetto di Donna",
            "Damengambit",
            "Gambito de dama",
        ],
        "opening.indian" => [
            "Indian Defence",
            "Défense indienne",
            "Difesa Indiana",
            "Indische Verteidigung",
            "Defensa india",
        ],
        "opening.grunfeld" => [
            "Grünfeld Defence",
            "Défense Grünfeld",
            "Difesa Grünfeld",
            "Grünfeld-Verteidigung",
            "Defensa Grünfeld",
        ],
        "opening.kings_knight" => [
            "King's Knight Opening",
            "Ouverture du cavalier du roi",
            "Apertura del Cavallo di Re",
            "Königsspringer-Eröffnung",
            "Apertura del caballo de rey",
        ],
        "opening.english" => [
            "English Opening",
            "Ouverture anglaise",
            "Apertura Inglese",
            "Englische Eröffnung",
            "Apertura inglesa",
        ],
        "opening.larsen" => [
            "Larsen Opening",
            "Ouverture Larsen",
            "Apertura Larsen",
            "Larsen-Eröffnung",
            "Apertura Larsen",
        ],
        "opening.vienna" => [
            "Vienna Game",
            "Partie de Vienne",
            "Partita Viennese",
            "Wiener Partie",
            "Partida de Viena",
        ],
        "opening.alekhine" => [
            "Alekhine Defence",
            "Défense Alekhine",
            "Difesa Alekhine",
            "Aljechin-Verteidigung",
            "Defensa Alekhine",
        ],
        "opening.dutch" => [
            "Dutch Defence",
            "Défense hollandaise",
            "Difesa Olandese",
            "Holländische Verteidigung",
            "Defensa holandesa",
        ],
        "engine.qwen4.desc" => [
            "Independent engine by Qwen4.",
            "Moteur indépendant de Qwen4.",
            "Motore indipendente di Qwen4.",
            "Unabhängige Engine von Qwen4.",
            "Motor independiente de Qwen4.",
        ],
        "engine.qwen4mxfp8sc.desc" => [
            "Single-core engine by Qwen4-MXFP8 (positional tapered eval).",
            "Moteur mono-cœur de Qwen4-MXFP8 (évaluation positionnelle).",
            "Motore single-core di Qwen4-MXFP8 (valutazione posizionale).",
            "Single-Core-Engine von Qwen4-MXFP8 (positionelle Bewertung).",
            "Motor de un solo núcleo de Qwen4-MXFP8 (evaluación posicional).",
        ],
        "engine.qwen4basalt.desc" => [
            "Parallel PVS engine by Qwen4 Basalt (transposition table, tapered positional evaluation, multi-core).",
            "Moteur PVS parallèle de Qwen4 Basalt (table de transposition, évaluation positionnelle progressive, multi-cœur).",
            "Motore PVS parallelo di Qwen4 Basalt (tabella di trasposizione, valutazione posizionale rastremata, multi-core).",
            "Parallele PVS-Engine von Qwen4 Basalt (Transposition Table, positionelle Tapered-Eval, Mehrkern).",
            "Motor PVS paralelo de Qwen4 Basalt (tabla de transposición, evaluación posicional progresiva, multinúcleo).",
        ],
        "engine.qwen4basaltsc.desc" => [
            "Single-core PVS engine by Qwen4 Basalt (transposition table, tapered positional evaluation).",
            "Moteur PVS mono-cœur de Qwen4 Basalt (table de transposition, évaluation positionnelle progressive).",
            "Motore PVS single-core di Qwen4 Basalt (tabella di trasposizione, valutazione posizionale rastremata).",
            "Single-Core-PVS-Engine von Qwen4 Basalt (Transposition Table, positionelle Tapered-Eval).",
            "Motor PVS de un solo núcleo de Qwen4 Basalt (tabla de transposición, evaluación posicional progresiva).",
        ],
        "engine.deepseekv41flash1214.desc" => [
            "Parallel alpha-beta engine by DeepSeek V4.1 Flash 1214 (tapered positional evaluation, multi-core).",
            "Moteur alpha-bêta parallèle de DeepSeek V4.1 Flash 1214 (évaluation positionnelle progressive, multi-cœur).",
            "Motore alpha-beta parallelo di DeepSeek V4.1 Flash 1214 (valutazione posizionale rastremata, multi-core).",
            "Parallele Alpha-Beta-Engine von DeepSeek V4.1 Flash 1214 (positionelle Tapered-Eval, Mehrkern).",
            "Motor alpha-beta paralelo de DeepSeek V4.1 Flash 1214 (evaluación posicional progresiva, multinúcleo).",
        ],
        "engine.deepseekv41flash1214sc.desc" => [
            "Single-core alpha-beta engine by DeepSeek V4.1 Flash 1214 (tapered positional evaluation).",
            "Moteur alpha-bêta mono-cœur de DeepSeek V4.1 Flash 1214 (évaluation positionnelle progressive).",
            "Motore alpha-beta single-core di DeepSeek V4.1 Flash 1214 (valutazione posizionale rastremata).",
            "Single-Core-Alpha-Beta-Engine von DeepSeek V4.1 Flash 1214 (positionelle Tapered-Eval).",
            "Motor alpha-beta de un solo núcleo de DeepSeek V4.1 Flash 1214 (evaluación posicional progresiva).",
        ],
        "engine.argon.desc" => [
            "Independent engine by Argon.",
            "Moteur indépendant d'Argon.",
            "Motore indipendente di Argon.",
            "Unabhängige Engine von Argon.",
            "Motor independiente de Argon.",
        ],
        "engine.glimmer.desc" => [
            "Parallel alpha-beta engine by Glimmer (tapered positional evaluation, multi-core).",
            "Moteur alpha-bêta parallèle de Glimmer (évaluation positionnelle progressive, multi-cœur).",
            "Motore alpha-beta parallelo di Glimmer (valutazione posizionale rastremata, multi-core).",
            "Parallele Alpha-Beta-Engine von Glimmer (positionelle Tapered-Eval, Mehrkern).",
            "Motor alpha-beta paralelo de Glimmer (evaluación posicional progresiva, multinúcleo).",
        ],
        "engine.glimmersc.desc" => [
            "Single-core alpha-beta engine by Glimmer (tapered positional evaluation).",
            "Moteur alpha-bêta mono-cœur de Glimmer (évaluation positionnelle progressive).",
            "Motore alpha-beta single-core di Glimmer (valutazione posizionale rastremata).",
            "Single-Core-Alpha-Beta-Engine von Glimmer (positionelle Tapered-Eval).",
            "Motor alpha-beta de un solo núcleo de Glimmer (evaluación posicional progresiva).",
        ],
        "engine.mistral5nano.desc" => [
            "Parallel alpha-beta engine by Mistral 5 Nano (tapered positional evaluation, multi-core).",
            "Moteur alpha-bêta parallèle de Mistral 5 Nano (évaluation positionnelle progressive, multi-cœur).",
            "Motore alpha-beta parallelo di Mistral 5 Nano (valutazione posizionale rastremata, multi-core).",
            "Parallele Alpha-Beta-Engine von Mistral 5 Nano (positionelle Tapered-Eval, Mehrkern).",
            "Motor alpha-beta paralelo de Mistral 5 Nano (evaluación posicional progresiva, multinúcleo).",
        ],
        "engine.mistral5nanosc.desc" => [
            "Single-core alpha-beta engine by Mistral 5 Nano (tapered positional evaluation).",
            "Moteur alpha-bêta mono-cœur de Mistral 5 Nano (évaluation positionnelle progressive).",
            "Motore alpha-beta single-core di Mistral 5 Nano (valutazione posizionale rastremata).",
            "Single-Core-Alpha-Beta-Engine von Mistral 5 Nano (positionelle Tapered-Eval).",
            "Motor alpha-beta de un solo núcleo de Mistral 5 Nano (evaluación posicional progresiva).",
        ],
        "engine.mistral5nanopyroclast.desc" => [
            "Parallel alpha-beta engine by Mistral 5 Nano Pyroclast (tapered positional evaluation, multi-core).",
            "Moteur alpha-bêta parallèle de Mistral 5 Nano Pyroclast (évaluation positionnelle progressive, multi-cœur).",
            "Motore alpha-beta parallelo di Mistral 5 Nano Pyroclast (valutazione posizionale rastremata, multi-core).",
            "Parallele Alpha-Beta-Engine von Mistral 5 Nano Pyroclast (positionelle Tapered-Eval, Mehrkern).",
            "Motor alpha-beta paralelo de Mistral 5 Nano Pyroclast (evaluación posicional progresiva, multinúcleo).",
        ],
        "engine.mistral5nanopyroclastsc.desc" => [
            "Single-core alpha-beta engine by Mistral 5 Nano Pyroclast (tapered positional evaluation).",
            "Moteur alpha-bêta mono-cœur de Mistral 5 Nano Pyroclast (évaluation positionnelle progressive).",
            "Motore alpha-beta single-core di Mistral 5 Nano Pyroclast (valutazione posizionale rastremata).",
            "Single-Core-Alpha-Beta-Engine von Mistral 5 Nano Pyroclast (positionelle Tapered-Eval).",
            "Motor alpha-beta de un solo núcleo de Mistral 5 Nano Pyroclast (evaluación posicional progresiva).",
        ],
        "engine.museember11.desc" => [
            "Parallel alpha-beta engine by Muse Ember 1.1 (tapered positional evaluation, multi-core).",
            "Moteur alpha-bêta parallèle de Muse Ember 1.1 (évaluation positionnelle progressive, multi-cœur).",
            "Motore alpha-beta parallelo di Muse Ember 1.1 (valutazione posizionale rastremata, multi-core).",
            "Parallele Alpha-Beta-Engine von Muse Ember 1.1 (positionelle Tapered-Eval, Mehrkern).",
            "Motor alpha-beta paralelo de Muse Ember 1.1 (evaluación posicional progresiva, multinúcleo).",
        ],
        "engine.museember11sc.desc" => [
            "Single-core alpha-beta engine by Muse Ember 1.1 (tapered positional evaluation).",
            "Moteur alpha-bêta mono-cœur de Muse Ember 1.1 (évaluation positionnelle progressive).",
            "Motore alpha-beta single-core di Muse Ember 1.1 (valutazione posizionale rastremata).",
            "Single-Core-Alpha-Beta-Engine von Muse Ember 1.1 (positionelle Tapered-Eval).",
            "Motor alpha-beta de un solo núcleo de Muse Ember 1.1 (evaluación posicional progresiva).",
        ],
        "engine.random.desc" => [
            "Seeded random legal moves, for tests only.",
            "Coups légaux aléatoires (graine), pour tests uniquement.",
            "Mosse legali casuali con seed, solo per test.",
            "Zufällige legale Züge mit Seed, nur für Tests.",
            "Movimientos legales aleatorios con semilla, solo para pruebas.",
        ],
        "feat.id" => ["iterative deepening", "approfondissement itératif", "approfondimento iterativo", "iterative Vertiefung", "profundización iterativa"],
        "feat.pvs" => ["PVS", "PVS", "PVS", "PVS", "PVS"],
        "feat.ab" => ["alpha-beta", "alpha-bêta", "alpha-beta", "Alpha-Beta", "alfa-beta"],
        "feat.qs" => ["quiescence search", "recherche de quiétude", "ricerca di quiescenza", "Quieszenzsuche", "búsqueda de quietud"],
        "feat.tt" => ["transposition table", "table de transposition", "tabella di trasposizione", "Transpositionstabelle", "tabla de transposición"],
        "feat.order" => ["killer/history ordering", "ordonnancement tueurs/historique", "ordinamento killer/storia", "Killer-History-Ordnung", "ordenación killer/historial"],
        "feat.mvv" => ["MVV-LVA ordering", "ordonnancement MVV-LVA", "ordinamento MVV-LVA", "MVV-LVA-Ordnung", "ordenación MVV-LVA"],
        "feat.lmr" => ["late move reductions", "réductions de coups tardifs", "riduzioni dei mossi tardivi", "Late-Move-Reduktionen", "reducciones de jugadas tardías"],
        "feat.ext" => ["check extensions", "extensions d'échec", "estensioni di scacco", "Schacherweiterungen", "extensiones de jaque"],
        "feat.tapered" => ["tapered evaluation", "évaluation progressive", "valutazione rastremata", "Tapered-Evaluation", "evaluación progresiva"],
        "feat.pst" => ["piece-square tables", "tables de pièces sur cases", "tabelle pezzo-casa", "Figuren-Feld-Tabellen", "tablas pieza-casilla"],
        "feat.pawn" => ["pawn structure", "structure des pions", "struttura dei pedoni", "Bauernstruktur", "estructura de peones"],
        "feat.mobility" => ["mobility", "mobilité", "mobilità", "Mobilität", "movilidad"],
        "feat.king" => ["king safety", "sécurité du roi", "sicurezza del re", "Königssicherheit", "seguridad del rey"],
        "feat.checkq" => ["check evasions in quiescence", "évasions d'échec en quiétude", "evasioni di scacco in quiescenza", "Schachausweichen in der Quieszenz", "evasiones de jaque en la quietud"],
        "feat.delta" => ["delta pruning", "élagage delta", "potatura delta", "Delta-Pruning", "poda delta"],
        "feat.parallel" => ["deterministic parallel root search", "recherche racine parallèle déterministe", "ricerca radice parallela deterministica", "deterministische parallele Wurzelsuche", "búsqueda raíz paralela determinista"],
        _ => return None,
    })
}

pub const KEYS: &[&str] = &[
    "app.new_game",
    "app.undo",
    "app.flip",
    "app.turn",
    "app.white",
    "app.black",
    "app.human",
    "app.check",
    "app.checkmate",
    "app.stalemate",
    "app.draw",
    "app.engines",
    "app.multicore",
    "app.auto",
    "app.language",
    "app.mode_vs",
    "app.mode_match",
    "app.mode_tournament",
    "app.mode_analysis",
    "app.mode_two",
    "app.opponent_engine",
    "app.white_engine",
    "app.black_engine",
    "app.analysis_engine",
    "app.hint",
    "app.play",
    "app.pause",
    "app.games",
    "app.budget",
    "app.budget_depth",
    "app.budget_time",
    "app.speed",
    "app.speed_instant",
    "app.speed_watch",
    "app.speed_calm",
    "app.standings",
    "app.score_chart",
    "app.eval_chart",
    "app.match_progress",
    "app.depth_label",
    "app.score",
    "app.engine",
    "app.opening",
    "menu.file",
    "menu.game",
    "menu.view",
    "menu.help",
    "file.new_white",
    "file.new_black",
    "file.new_random",
    "file.load_fen",
    "file.copy_fen",
    "file.export_pgn",
    "file.exit",
    "view.auto_analysis",
    "view.coach",
    "view.visual_hints",
    "view.move_colors",
    "view.board_3d",
    "view.board_3d_shadows",
    "view.board_3d_reflections",
    "view.board_3d_renderer",
    "renderer.gpu",
    "renderer.cpu",
    "help.about",
    "help.show_log",
    "app.load_position",
    "app.system_default",
    "app.theme",
    "app.theme_system",
    "app.theme_light",
    "app.theme_dark",
    "dialog.close",
    "dialog.copy",
    "dialog.about_commands",
    "about.tagline",
    "about.version",
    "about.controls",
    "about.singlecore",
    "dialog.error_title",
    "dialog.focus_fen",
    "error.fen_invalid",
    "error.fen_hint",
    "error.engine_failed",
    "error.engine_hint",
    "app.history",
    "tip.new_game",
    "tip.multicore",
    "tip.undo",
    "tip.flip",
    "tip.hint",
    "tip.play",
    "tip.pause",
    "tip.resume",
    "tip.history_back",
    "tip.history_forward",
    "tip.opening_end",
    "tip.random_opening",
    "tip.board_3d",
    "tip.board_3d_shadows",
    "tip.board_3d_reflections",
    "tip.board_3d_renderer",
    "app.thinking",
    "app.nodes",
    "app.elapsed",
    "app.best",
    "app.pv",
    "app.none",
    "menu.save_game",
    "menu.load_game",
    "dialog.game_files",
    "dialog.save",
    "dialog.delete",
    "dialog.file_name",
    "dialog.overwrite",
    "dialog.overwrite_confirm",
    "error.save_invalid",
    "error.save_hint",
    "error.save_failed",
    "error.save_io_hint",
    "error.illegal_move",
    "error.illegal_move_message",
    "error.illegal_hint",
    "error.port_hint",
    "coach.best",
    "coach.good",
    "coach.inaccuracy",
    "coach.mistake",
    "coach.blunder",
    "coach.capture",
    "coach.check_fact",
    "piece.pawn",
    "piece.knight",
    "piece.bishop",
    "piece.rook",
    "piece.queen",
    "app.material",
    "opening.kings_pawn",
    "opening.ruy_lopez",
    "opening.italian",
    "opening.giuoco_piano",
    "opening.kings_gambit",
    "opening.sicilian",
    "opening.sicilian_najdorf",
    "opening.french",
    "opening.caro_kann",
    "opening.scandinavian",
    "opening.modern",
    "opening.queens_gambit",
    "opening.indian",
    "opening.grunfeld",
    "opening.kings_knight",
    "opening.english",
    "opening.larsen",
    "opening.vienna",
    "opening.alekhine",
    "opening.dutch",
    "engine.qwen4.desc",
    "engine.qwen4mxfp8sc.desc",
    "engine.qwen4basalt.desc",
    "engine.qwen4basaltsc.desc",
    "engine.deepseekv41flash1214.desc",
    "engine.deepseekv41flash1214sc.desc",
    "engine.argon.desc",
    "engine.glimmer.desc",
    "engine.glimmersc.desc",
    "engine.mistral5nano.desc",
    "engine.mistral5nanosc.desc",
    "engine.mistral5nanopyroclast.desc",
    "engine.mistral5nanopyroclastsc.desc",
    "engine.museember11.desc",
    "engine.museember11sc.desc",
    "engine.random.desc",
    "feat.id",
    "feat.pvs",
    "feat.ab",
    "feat.qs",
    "feat.tt",
    "feat.order",
    "feat.mvv",
    "feat.lmr",
    "feat.ext",
    "feat.tapered",
    "feat.pst",
    "feat.pawn",
    "feat.mobility",
    "feat.king",
    "feat.checkq",
    "feat.delta",
    "feat.parallel",
];

/// Resolve `auto`/unknown codes: follow the given system locale when it
/// is one of the five (`it_IT.UTF-8` → `it`), else English.
pub fn resolve(code: &str, system_locale: Option<&str>) -> &'static str {
    let code = code.trim().to_lowercase();
    if code != "auto" && !code.is_empty() {
        return CODES.iter().find(|c| **c == code).copied().unwrap_or("en");
    }
    if let Some(loc) = system_locale {
        let prefix: String = loc
            .trim()
            .to_lowercase()
            .chars()
            .take_while(|c| c.is_ascii_lowercase())
            .collect();
        if let Some(found) = CODES.iter().find(|c| **c == prefix) {
            return found;
        }
    }
    "en"
}

/// System locale from the environment (`LC_ALL`, `LC_MESSAGES`, `LANG`).
pub fn system_locale() -> Option<String> {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(v) = std::env::var(var) {
            if !v.trim().is_empty() {
                return Some(v);
            }
        }
    }
    None
}

/// Translate `key` for `code`, substituting `{0}`, `{1}`… from `args`.
/// Missing keys fall back to the key text itself; missing translations
/// (empty cells) fall back to English.
pub fn tr(code: &str, key: &str, args: &[&str]) -> String {
    let Some(row) = row(key) else { return key.to_string() };
    let idx = CODES.iter().position(|c| *c == code).unwrap_or(0);
    let cell = row[idx];
    let fmt = if cell.is_empty() { row[0] } else { cell };
    let mut out = fmt.to_string();
    for (i, arg) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), arg);
    }
    out
}

/// Test hook: (row count, keys with an incomplete row or bad placeholders).
pub fn debug_stats() -> (usize, Vec<String>) {
    let mut bad = Vec::new();
    for key in KEYS {
        let Some(r) = row(key) else {
            bad.push(format!("{key}: missing row"));
            continue;
        };
        if r.iter().any(|c| c.is_empty()) {
            bad.push(format!("{key}: empty cell"));
            continue;
        }
        let want: Vec<String> = placeholders(r[0]);
        if r.iter().any(|c| placeholders(c) != want) {
            bad.push(format!("{key}: placeholder mismatch"));
        }
    }
    (KEYS.len(), bad)
}

fn placeholders(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'{' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && j < bytes.len() && bytes[j] == b'}' {
                out.push(s[i..=j].to_string());
            }
            i = j;
        }
        i += 1;
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_rows_complete_with_matching_placeholders() {
        let (rows, bad) = debug_stats();
        assert!(rows >= 10);
        assert!(bad.is_empty(), "bad l10n rows: {bad:?}");
        for code in CODES {
            assert!(!tr(code, "app.new_game", &[]).is_empty());
        }
    }

    #[test]
    fn spots_and_fallbacks() {
        assert_eq!(tr("fr", "app.turn", &[]), "Trait aux");
        assert_eq!(tr("it", "app.new_game", &[]), "Nuova partita");
        assert_eq!(tr("de", "app.check", &[]), "Schach!");
        assert_eq!(tr("es", "app.undo", &[]), "Deshacer");
        assert_eq!(tr("en", "no.such.key", &[]), "no.such.key");
        assert_eq!(
            tr("it", "app.checkmate", &["Bianchi"]),
            "Scacco matto — vincono i Bianchi"
        );
    }

    #[test]
    fn resolve_auto_and_unknown() {
        assert_eq!(resolve("auto", Some("it_IT.UTF-8")), "it");
        assert_eq!(resolve("auto", Some("fr_FR")), "fr");
        assert_eq!(resolve("auto", Some("xx_YY")), "en");
        assert_eq!(resolve("auto", None), "en");
        assert_eq!(resolve("de", Some("it_IT")), "de");
        assert_eq!(resolve("xx", None), "en");
        assert_eq!(resolve("", Some("es_ES")), "es");
    }

    #[test]
    fn literal_tr_keys_exist_in_table() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().map_or(false, |x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        walk(&src, &mut files);
        let known: std::collections::HashSet<&str> = KEYS.iter().copied().collect();
        let mut missing = Vec::new();
        for f in files {
            if f.file_name().map_or(false, |n| n == "l10n.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            for part in text.split(".tr(\"").skip(1) {
                if let Some(end) = part.find('"') {
                    let key = &part[..end];
                    if !known.contains(key) {
                        missing.push(format!("{}: {key}", f.display()));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "tr() keys missing from KEYS: {missing:?}");
    }
}
