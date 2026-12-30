//! Todos los textos de la ventana, en inglés, alemán, francés, italiano y español.
//! `{0}`, `{1}`… se sustituyen por valores ya escritos con el formato de cada idioma.
pub use astra::lang::{fill, index, lang, parse, set, system, Lang, Text, LANGS};

/// Singular y plural.
#[derive(Clone, Copy)]
pub struct Noun(pub Text, pub Text);

macro_rules! texts {
    ($($name:ident: $en:literal | $de:literal | $fr:literal | $it:literal | $es:literal;)*) => {
        $(pub const $name: Text = Text([$en, $de, $fr, $it, $es]);)*
        #[cfg(test)]
        pub const CATALOG: &[(&str, Text)] = &[$((stringify!($name), $name)),*];
    };
}

pub const FILES: Noun = Noun(FILE_1, FILE_N);
pub const THREADS: Noun = Noun(THREAD_1, THREAD_N);
pub const DUPLICATES: Noun = Noun(DUPLICATE_1, DUPLICATE_N);
pub const BATCHES: Noun = Noun(BATCH_1, BATCH_N);
pub const THUMBNAILS: Noun = Noun(THUMBNAIL_1, THUMBNAIL_N);
pub const DIFFERENCES: Noun = Noun(DIFFERENCE_1, DIFFERENCE_N);

texts! {
    FILE_1: "{0} file" | "{0} Datei" | "{0} fichier" | "{0} file" | "{0} archivo";
    FILE_N: "{0} files" | "{0} Dateien" | "{0} fichiers" | "{0} file" | "{0} archivos";
    THREAD_1: "{0} thread" | "{0} Thread" | "{0} thread" | "{0} thread" | "{0} hilo";
    THREAD_N: "{0} threads" | "{0} Threads" | "{0} threads" | "{0} thread" | "{0} hilos";
    DUPLICATE_1: "{0} duplicate" | "{0} Duplikat" | "{0} doublon" | "{0} duplicato" | "{0} duplicado";
    DUPLICATE_N: "{0} duplicates" | "{0} Duplikate" | "{0} doublons" | "{0} duplicati" | "{0} duplicados";
    BATCH_1: "{0} batch" | "{0} Teil" | "{0} lot" | "{0} lotto" | "{0} lote";
    BATCH_N: "{0} batches" | "{0} Teile" | "{0} lots" | "{0} lotti" | "{0} lotes";
    THUMBNAIL_1: "{0} thumbnail" | "{0} Miniaturbild" | "{0} miniature" | "{0} miniatura" | "{0} miniatura";
    THUMBNAIL_N: "{0} thumbnails" | "{0} Miniaturbilder" | "{0} miniatures" | "{0} miniature" | "{0} miniaturas";
    DIFFERENCE_1: "{0} difference" | "{0} Unterschied" | "{0} différence" | "{0} differenza" | "{0} diferencia";
    DIFFERENCE_N: "{0} differences" | "{0} Unterschiede" | "{0} différences" | "{0} differenze" | "{0} diferencias";

    // Cabecera y pie
    HOME: "Home" | "Start" | "Accueil" | "Home" | "Inicio";
    HOME_TIP: "Go to the home screen" | "Zur Startseite" | "Aller à l’accueil" | "Vai alla schermata iniziale" | "Ir al inicio";
    OPEN_ARCHIVE: "Open archive" | "Archiv öffnen" | "Ouvrir une archive" | "Apri archivio" | "Abrir archivo";
    OPEN_TIP: "Open a .pcs archive   ·   {0}" | ".pcs-Archiv öffnen   ·   {0}" | "Ouvrir une archive .pcs   ·   {0}" | "Apri un archivio .pcs   ·   {0}" | "Abrir .pcs   ·   {0}";
    SETTINGS: "Settings" | "Einstellungen" | "Réglages" | "Impostazioni" | "Ajustes";
    STATUS_LOCAL: "Everything runs on this computer" | "Alles läuft auf diesem Computer" | "Tout se passe sur cet ordinateur" | "Tutto avviene su questo computer" | "Procesamiento local";
    STATUS_READ: "Archive open, read-only" | "Archiv schreibgeschützt geöffnet" | "Archive ouverte en lecture seule" | "Archivio aperto in sola lettura" | "Archivo abierto en modo de lectura";
    STATUS_SAFE: "Your originals are never modified" | "Die Originale werden nicht verändert" | "Les originaux ne sont pas modifiés" | "Gli originali non vengono modificati" | "Los originales no se modifican";
    DROP_OPEN: "Drop to open the archive" | "Loslassen, um das Archiv zu öffnen" | "Déposez pour ouvrir l’archive" | "Rilascia per aprire l’archivio" | "Suelta para abrir el archivo";
    DROP_ADD: "Drop to add to the collection" | "Loslassen, um zur Sammlung hinzuzufügen" | "Déposez pour ajouter à la collection" | "Rilascia per aggiungere alla raccolta" | "Suelta para añadir a la colección";

    // Inicio
    LOSSLESS_CAPS: "LOSSLESS" | "VERLUSTFREI" | "SANS PERTE" | "SENZA PERDITA" | "SIN PÉRDIDA";
    HERO: "Compress photos" | "Fotos komprimieren" | "Compresser des photos" | "Comprimi foto" | "Comprimir fotos";
    HERO_SUB: "Drop your photos or a whole folder here." | "Zieh deine Fotos oder einen ganzen Ordner hierher." | "Déposez ici vos photos ou un dossier entier." | "Trascina qui le tue foto o un’intera cartella." | "Arrastra aquí tus fotos o una carpeta completa.";
    CHOOSE_FOLDER: "Choose folder" | "Ordner wählen" | "Choisir un dossier" | "Scegli cartella" | "Elegir carpeta";
    CHOOSE_FOLDER_TIP: "Add a folder, including its subfolders   ·   {0}" | "Ordner mit allen Unterordnern hinzufügen   ·   {0}" | "Ajouter un dossier et ses sous-dossiers   ·   {0}" | "Aggiungi una cartella con le sottocartelle   ·   {0}" | "Añadir una carpeta, incluidas las subcarpetas   ·   {0}";
    CHOOSE_FILES: "Choose files" | "Dateien wählen" | "Choisir des fichiers" | "Scegli file" | "Elegir archivos";
    CHOOSE_FILES_TIP: "Add individual files   ·   {0}" | "Einzelne Dateien hinzufügen   ·   {0}" | "Ajouter des fichiers séparés   ·   {0}" | "Aggiungi singoli file   ·   {0}" | "Añadir archivos sueltos   ·   {0}";
    TILE_OPEN: "Open and extract" | "Öffnen und entpacken" | "Ouvrir et extraire" | "Apri ed estrai" | "Abrir y extraer";
    TILE_OPEN_SUB: ".pcs archives" | ".pcs-Archive" | "Archives .pcs" | "Archivi .pcs" | "Archivos .pcs";
    TILE_VERIFY: "Verify archive" | "Archiv prüfen" | "Vérifier une archive" | "Verifica archivio" | "Verificar archivo";
    TILE_VERIFY_SUB: "Check its integrity" | "Integrität kontrollieren" | "Contrôler son intégrité" | "Controlla l’integrità" | "Revisa su integridad";
    LOSSY: "Lossy compression" | "Verlustbehaftet" | "Compression avec perte" | "Compressione con perdita" | "Compresión con pérdida";
    TILE_LOSSY_SUB: "Keeps the metadata" | "Metadaten bleiben" | "Garde les métadonnées" | "Mantiene i metadati" | "Mantén los metadatos";
    RECENT: "Recent archives" | "Zuletzt verwendet" | "Archives récentes" | "Archivi recenti" | "Archivos recientes";
    CLEAR_HISTORY: "Clear history" | "Verlauf löschen" | "Effacer l’historique" | "Cancella cronologia" | "Borrar historial";
    RECENT_EMPTY: "Archives you create or open will appear here." | "Hier erscheinen Archive, die du erstellst oder öffnest." | "Les archives créées ou ouvertes apparaîtront ici." | "Qui compariranno gli archivi che crei o apri." | "Aquí aparecerán los archivos que crees o abras.";
    RECENT_OFF: "History is turned off in Settings." | "Der Verlauf ist in den Einstellungen deaktiviert." | "L’historique est désactivé dans les réglages." | "La cronologia è disattivata nelle impostazioni." | "El historial está desactivado en Ajustes.";
    TODAY: "Today, {0}" | "Heute, {0}" | "Aujourd’hui, {0}" | "Oggi, {0}" | "Hoy, {0}";

    // Colección
    CREATE_ARCHIVE: "Create archive" | "Archiv erstellen" | "Créer une archive" | "Crea archivio" | "Crear archivo";
    NEW_COLLECTION: "New collection" | "Neue Sammlung" | "Nouvelle collection" | "Nuova raccolta" | "Nueva colección";
    COLLECTION: "Collection" | "Sammlung" | "Collection" | "Raccolta" | "Colección";
    ADD_FOLDER: "Add folder" | "Ordner hinzufügen" | "Ajouter un dossier" | "Aggiungi cartella" | "Añadir carpeta";
    ADD: "Add" | "Hinzufügen" | "Ajouter" | "Aggiungi" | "Añadir";
    SORT_TIP: "Sort by name, size or date" | "Nach Name, Größe oder Datum sortieren" | "Trier par nom, taille ou date" | "Ordina per nome, dimensione o data" | "Ordenar por nombre, tamaño o fecha";
    SORT_NAME: "Name" | "Name" | "Nom" | "Nome" | "Nombre";
    SORT_SIZE: "Size" | "Größe" | "Taille" | "Dimensione" | "Tamaño";
    SORT_DATE: "Date" | "Datum" | "Date" | "Data" | "Fecha";
    GRID: "Grid" | "Raster" | "Grille" | "Griglia" | "Cuadrícula";
    LIST: "List" | "Liste" | "Liste" | "Elenco" | "Lista";
    SEARCH: "Search the collection" | "In der Sammlung suchen" | "Rechercher dans la collection" | "Cerca nella raccolta" | "Buscar en la colección";
    SEARCH_ARCHIVE: "Search by name, camera or date" | "Nach Name, Kamera oder Datum suchen" | "Rechercher par nom, appareil ou date" | "Cerca per nome, fotocamera o data" | "Buscar por nombre, cámara o fecha";
    SEARCH_TIP: "Searches names, extensions and folders. Use quotes for an exact phrase.   ·   {0}" | "Sucht in Namen, Endungen und Ordnern. Anführungszeichen für eine genaue Wortfolge.   ·   {0}" | "Cherche dans les noms, extensions et dossiers. Guillemets pour une expression exacte.   ·   {0}" | "Cerca per nome, estensione o cartella. Usa le virgolette per una frase esatta.   ·   {0}" | "Busca por nombre, extensión o carpeta. Usa comillas para una frase.   ·   {0}";
    SEARCH_ARCHIVE_TIP: "Searches names, dates, cameras, lenses and compression methods. Use quotes for an exact phrase.   ·   {0}" | "Sucht nach Name, Datum, Kamera, Objektiv und Kompressionsverfahren. Anführungszeichen für eine genaue Wortfolge.   ·   {0}" | "Cherche par nom, date, appareil, objectif ou méthode de compression. Guillemets pour une expression exacte.   ·   {0}" | "Cerca per nome, data, fotocamera, obiettivo o metodo di compressione. Usa le virgolette per una frase esatta.   ·   {0}" | "Busca por nombre, fecha, cámara, objetivo o método de compresión. Usa comillas para una frase.   ·   {0}";
    CLEAR_SEARCH: "Clear search" | "Suche leeren" | "Effacer la recherche" | "Cancella ricerca" | "Borrar búsqueda";
    NO_MATCHES: "No matches" | "Keine Treffer" | "Aucun résultat" | "Nessun risultato" | "Sin coincidencias";
    LIST_EMPTY: "The list is empty. Add photos or undo the last change." | "Die Liste ist leer. Füge Fotos hinzu oder mach die letzte Änderung rückgängig." | "La liste est vide. Ajoutez des photos ou annulez la dernière modification." | "L’elenco è vuoto. Aggiungi foto o annulla l’ultima modifica." | "Lista vacía. Añade fotos o deshaz el último cambio.";
    ALL: "All" | "Alle" | "Tout" | "Tutti" | "Todo";
    VIDEOS: "Videos" | "Videos" | "Vidéos" | "Video" | "Vídeos";
    OTHERS: "Other" | "Andere" | "Autres" | "Altri" | "Otros";
    RECODED_JPG: "Re-encoded JPG" | "Neu kodierte JPG" | "JPG réencodés" | "JPG ricodificati" | "JPG recodificados";
    DUPLICATED: "Duplicates" | "Duplikate" | "Doublons" | "Duplicati" | "Duplicados";
    REVIEW: "Review" | "Prüfen" | "À vérifier" | "Da controllare" | "Revisar";
    FILTER_TIP: "Filter the view. “Visible only” keeps just these results in the list." | "Ansicht filtern. „Nur sichtbare“ behält nur diese Ergebnisse in der Liste." | "Filtrer l’affichage. « Visibles seulement » ne garde que ces résultats dans la liste." | "Filtra la vista. «Solo visibili» mantiene nell’elenco solo questi risultati." | "Filtrar la vista. «Solo visibles» conserva únicamente los resultados en la lista.";
    FILTER_READ_TIP: "Filter the view by file type" | "Ansicht nach Dateityp filtern" | "Filtrer l’affichage par type de fichier" | "Filtra la vista per tipo di file" | "Filtrar la vista por tipo de archivo";
    REVIEW_TIP: "Differences from the last comparison with a folder" | "Unterschiede beim letzten Vergleich mit einem Ordner" | "Différences de la dernière comparaison avec un dossier" | "Differenze dell’ultimo confronto con una cartella" | "Diferencias en la última comparación con una carpeta";
    SELECT_ALL: "Select all" | "Alle auswählen" | "Tout sélectionner" | "Seleziona tutto" | "Seleccionar todo";
    SELECT_NONE: "Clear selection" | "Auswahl aufheben" | "Tout désélectionner" | "Deseleziona tutto" | "Desmarcar todo";
    REMOVE: "Remove" | "Entfernen" | "Retirer" | "Rimuovi" | "Quitar";
    REMOVE_TIP: "Remove from the list without deleting from disk   ·   {0}" | "Aus der Liste entfernen, ohne von der Festplatte zu löschen   ·   {0}" | "Retirer de la liste sans effacer du disque   ·   {0}" | "Rimuovi dall’elenco senza eliminare dal disco   ·   {0}" | "Quitar de la lista, sin borrar del disco   ·   {0}";
    KEEP: "Selection only" | "Nur Auswahl" | "Sélection seulement" | "Solo selezione" | "Solo selección";
    KEEP_TIP: "Remove everything you haven’t selected from the list" | "Alles nicht Ausgewählte aus der Liste entfernen" | "Retirer de la liste tout ce qui n’est pas sélectionné" | "Rimuovi dall’elenco tutto ciò che non è selezionato" | "Quitar de la lista todo lo que no has seleccionado";
    KEEP_VISIBLE: "Visible only" | "Nur sichtbare" | "Visibles seulement" | "Solo visibili" | "Solo visibles";
    KEEP_VISIBLE_TIP: "Keep only the results of the current view in the list" | "Nur die Ergebnisse der aktuellen Ansicht in der Liste behalten" | "Ne garder dans la liste que les résultats affichés" | "Mantieni nell’elenco solo i risultati della vista attuale" | "Conservar en la lista solo los resultados de la vista actual";
    UNDO: "Undo" | "Rückgängig" | "Annuler" | "Annulla" | "Deshacer";
    UNDO_TIP: "Undo the last change to the list   ·   {0}" | "Letzte Änderung der Liste rückgängig machen   ·   {0}" | "Annuler la dernière modification de la liste   ·   {0}" | "Annulla l’ultima modifica dell’elenco   ·   {0}" | "Deshacer el último cambio en la lista   ·   {0}";
    HINT_PREVIEW: "Double-click to preview" | "Doppelklick für Vorschau" | "Double-cliquez pour un aperçu" | "Doppio clic per l’anteprima" | "Doble clic para previsualizar";
    SELECTED_1: "1 selected  ·  {0}" | "1 ausgewählt  ·  {0}" | "1 sélectionné  ·  {0}" | "1 selezionato  ·  {0}" | "1 seleccionado  ·  {0}";
    SELECTED_N: "{0} selected  ·  {1}" | "{0} ausgewählt  ·  {1}" | "{0} sélectionnés  ·  {1}" | "{0} selezionati  ·  {1}" | "{0} seleccionados  ·  {1}";
    N_OF: "{0} of {1}" | "{0} von {1}" | "{0} sur {1}" | "{0} di {1}" | "{0} de {1}";

    // Panel de creación
    COMPRESSION: "Compression" | "Komprimierung" | "Compression" | "Compressione" | "Compresión";
    PROFILE_CAPS: "PROFILE" | "PROFIL" | "PROFIL" | "PROFILO" | "PERFIL";
    RAPID: "Fast" | "Schnell" | "Rapide" | "Rapida" | "Rápida";
    BALANCED: "Balanced" | "Ausgewogen" | "Équilibrée" | "Bilanciata" | "Equilibrada";
    DENSE: "Maximum" | "Maximal" | "Maximale" | "Massima" | "Máxima";
    RAPID_SUB: "Independent photos" | "Unabhängige Fotos" | "Photos indépendantes" | "Foto indipendenti" | "Fotos independientes";
    BALANCED_SUB: "Compact network · in groups" | "Kompaktes Netz · in Gruppen" | "Réseau compact · par groupes" | "Rete compatta · a gruppi" | "Red compacta · por grupos";
    DENSE_SUB: "Long groups · more time" | "Lange Gruppen · mehr Zeit" | "Longs groupes · plus de temps" | "Gruppi lunghi · più tempo" | "Grupos largos · más tiempo";
    RAPID_TIP: "Puts speed first and lets you reach each photo on its own. No networks needed." | "Tempo hat Vorrang, jedes Foto ist einzeln zugänglich. Keine Netze nötig." | "Privilégie la vitesse et l’accès à chaque photo séparément. Aucun réseau nécessaire." | "Dà priorità alla velocità e all’accesso a ogni singola foto. Non richiede reti." | "Prioriza la velocidad y el acceso individual a cada foto. No requiere redes.";
    BALANCED_TIP: "For whole collections. Groups up to 32 photos to keep extraction short." | "Für ganze Sammlungen. Gruppiert bis zu 32 Fotos, damit das Entpacken kurz bleibt." | "Pour des collections entières. Regroupe jusqu’à 32 photos pour une extraction plus courte." | "Per intere raccolte. Raggruppa fino a 32 foto per accorciare l’estrazione." | "Admite colecciones completas. Agrupa hasta 32 fotos para acortar la extracción.";
    DENSE_TIP: "Groups up to 256 photos. Recovering one picture may require rebuilding the earlier ones in its group." | "Gruppiert bis zu 256 Fotos. Für ein einzelnes Bild müssen eventuell die vorherigen der Gruppe wiederhergestellt werden." | "Regroupe jusqu’à 256 photos. Récupérer une image peut demander de reconstruire les précédentes de son groupe." | "Raggruppa fino a 256 foto. Recuperare un’immagine può richiedere di ricostruire le precedenti del gruppo." | "Agrupa hasta 256 fotos. Recuperar una imagen puede requerir reconstruir las anteriores de su grupo.";
    RECODE: "Re-encode" | "Neu kodieren" | "Réencoder" | "Ricodifica" | "Recodificar";
    RECODE_TIP: "Minimal loss in exchange for a much better compression ratio. EXIF and metadata are kept." | "Minimaler Verlust für eine deutlich stärkere Komprimierung. EXIF und Metadaten bleiben erhalten." | "Une perte minime pour un taux de compression bien meilleur. L’EXIF et les métadonnées sont conservés." | "Una perdita minima in cambio di una compressione molto maggiore. EXIF e metadati vengono mantenuti." | "Con una pérdida mínima, a cambio de un ratio de compresión mucho mayor. Se mantiene EXIF y metadatos.";
    COMPARE_ONE: "Compare a photo…" | "Ein Foto vergleichen…" | "Comparer une photo…" | "Confronta una foto…" | "Comparar una foto…";
    PROTECT: "Protect with a password" | "Mit Passwort schützen" | "Protéger par mot de passe" | "Proteggi con password" | "Proteger con contraseña";
    MORE_SETTINGS: "More settings…" | "Mehr Optionen…" | "Plus de réglages…" | "Altre opzioni…" | "Más ajustes…";
    BY_BATCHES: "Create in batches…" | "In Teilen erstellen…" | "Créer par lots…" | "Crea a lotti…" | "Crear por lotes…";
    BY_BATCHES_TIP: "Splits the collection into several independent .pcs archives. You can carry on another day." | "Teilt die Sammlung auf mehrere unabhängige .pcs-Archive auf. Du kannst an einem anderen Tag weitermachen." | "Répartit la collection en plusieurs archives .pcs indépendantes. Vous pouvez continuer un autre jour." | "Divide la raccolta in più archivi .pcs indipendenti. Puoi continuare un altro giorno." | "Reparte la colección en varios archivos .pcs independientes. Puedes continuar otro día.";
    CREATE_N: "Create archive ({0})…" | "Archiv erstellen ({0})…" | "Créer l’archive ({0})…" | "Crea archivio ({0})…" | "Crear archivo ({0})…";
    CREATE_ALL_TIP: "The whole list is included ({0}). To limit it to the filter, use “Visible only”." | "Die ganze Liste wird übernommen ({0}). Mit „Nur sichtbare“ beschränkst du sie auf den Filter." | "Toute la liste est incluse ({0}). Pour la limiter au filtre, utilisez « Visibles seulement »." | "Viene incluso l’intero elenco ({0}). Per limitarlo al filtro usa «Solo visibili»." | "Se incluye la lista completa ({0}). Para limitarla al filtro pulsa «Solo visibles».";
    DISCARD: "Discard collection" | "Sammlung verwerfen" | "Abandonner la collection" | "Scarta raccolta" | "Descartar colección";
    SAVE_COPIES_N: "Save copies ({0})…" | "Kopien speichern ({0})…" | "Enregistrer les copies ({0})…" | "Salva copie ({0})…" | "Guardar copias ({0})…";
    COPIES_1: "Saves lossy JPEG copies in another folder. Keeps the metadata, resolution and date of every JPEG." | "Speichert verlustbehaftete JPEG-Kopien in einem anderen Ordner. Metadaten, Auflösung und Datum jedes JPEG bleiben erhalten." | "Enregistre des copies JPEG avec perte dans un autre dossier. Conserve les métadonnées, la résolution et la date de chaque JPEG." | "Salva copie JPEG con perdita in un’altra cartella. Mantiene metadati, risoluzione e data di ogni JPEG." | "Guarda copias JPEG con pérdida en otra carpeta. Mantiene los metadatos, la resolución y la fecha de cada JPEG.";
    COPIES_2: "Re-encoding is lossy. Your originals stay untouched." | "Das Neukodieren ist verlustbehaftet. Deine Originale bleiben unberührt." | "Le réencodage entraîne une perte. Vos originaux restent intacts." | "La ricodifica comporta una perdita. I tuoi originali restano intatti." | "La recodificación tiene pérdida. Tus originales se quedan intactos.";
    COPIES_3: "A JPEG that is already smaller, or not compatible, is copied unchanged." | "Ist ein JPEG bereits kleiner oder nicht kompatibel, wird es unverändert kopiert." | "Un JPEG déjà plus petit ou incompatible est copié sans changement." | "Se il JPEG occupa già meno spazio o non è compatibile, viene copiato senza modifiche." | "Si el JPEG ya ocupa menos o es incompatible, se copia sin cambios.";

    // Archivo abierto
    SUMMARY: "Summary" | "Übersicht" | "Résumé" | "Riepilogo" | "Resumen";
    LESS: "{0} smaller" | "{0} kleiner" | "{0} de moins" | "{0} in meno" | "{0} menos";
    MORE: "{0} larger" | "{0} größer" | "{0} de plus" | "{0} in più" | "{0} más";
    FROM_TO: "{0} originally  →  {1}" | "{0} ursprünglich  →  {1}" | "{0} à l’origine  →  {1}" | "{0} in origine  →  {1}" | "{0} de origen  →  {1}";
    LOSSLESS: "Lossless" | "Verlustfrei" | "Sans perte" | "Senza perdita" | "Sin pérdida";
    N_RECODED_1: "{0} re-encoded JPG" | "{0} neu kodiertes JPG" | "{0} JPG réencodé" | "{0} JPG ricodificato" | "{0} JPG recodificado";
    N_RECODED_N: "{0} re-encoded JPGs" | "{0} neu kodierte JPG" | "{0} JPG réencodés" | "{0} JPG ricodificati" | "{0} JPG recodificados";
    PART_OF: "Batch {0} of {1} · Independent" | "Teil {0} von {1} · Unabhängig" | "Lot {0} sur {1} · Indépendant" | "Lotto {0} di {1} · Indipendente" | "Lote {0} de {1} · Independiente";
    PROTECTED: "Password protected" | "Passwortgeschützt" | "Protégée par mot de passe" | "Protetto con password" | "Protegido con contraseña";
    COMPARE_FOLDER: "Compare with a folder…" | "Mit einem Ordner vergleichen…" | "Comparer avec un dossier…" | "Confronta con una cartella…" | "Comparar con una carpeta…";
    COMPARE_FOLDER_TIP: "Checks every path in the index against your original photos or an extracted copy." | "Prüft alle Pfade des Index gegen deine Originalfotos oder eine entpackte Kopie." | "Vérifie tous les chemins de l’index face à vos photos d’origine ou à une extraction." | "Controlla tutti i percorsi dell’indice con le foto originali o con un’estrazione." | "Comprueba todas las rutas del índice contra tus fotos originales o una extracción.";
    EXPORT_HTML: "Export HTML gallery…" | "HTML-Galerie exportieren…" | "Exporter une galerie HTML…" | "Esporta galleria HTML…" | "Exportar galería HTML…";
    EXTRACT_SELECTION: "Extract selection ({0})…" | "Auswahl entpacken ({0})…" | "Extraire la sélection ({0})…" | "Estrai selezione ({0})…" | "Extraer selección ({0})…";
    EXTRACT_VISIBLE: "Extract visible ({0})…" | "Sichtbare entpacken ({0})…" | "Extraire les visibles ({0})…" | "Estrai visibili ({0})…" | "Extraer visibles ({0})…";
    EXTRACT_ALL: "Extract all…" | "Alles entpacken…" | "Tout extraire…" | "Estrai tutto…" | "Extraer todo…";
    CLEAR_FILTERS: "Clear filters" | "Filter entfernen" | "Retirer les filtres" | "Rimuovi filtri" | "Quitar filtros";
    VERIFY_DOTS: "Verify integrity…" | "Integrität prüfen…" | "Vérifier l’intégrité…" | "Verifica integrità…" | "Verificar integridad…";
    CODEC_NEURAL: "Neural" | "Neuronal" | "Neuronal" | "Neurale" | "Neuronal";
    CODEC_ORIGINAL: "Original" | "Original" | "Original" | "Originale" | "Original";
    CODEC_DUPLICATE: "Duplicate" | "Duplikat" | "Doublon" | "Duplicato" | "Duplicado";
    RECODED_ONE: "Re-encoded JPG" | "Neu kodiertes JPG" | "JPG réencodé" | "JPG ricodificato" | "JPG recodificado";

    // Carpetas
    FOLDERS_N: "Folders  {0}" | "Ordner  {0}" | "Dossiers  {0}" | "Cartelle  {0}" | "Carpetas  {0}";
    FOLDERS_TIP: "Filter by folder and subfolders" | "Nach Ordner und Unterordnern filtern" | "Filtrer par dossier et sous-dossiers" | "Filtra per cartella e sottocartelle" | "Filtrar por carpeta y subcarpetas";
    ALL_FOLDERS: "All folders" | "Alle Ordner" | "Tous les dossiers" | "Tutte le cartelle" | "Todas las carpetas";
    FOLDER_TITLE: "Filter by folder" | "Nach Ordner filtern" | "Filtrer par dossier" | "Filtra per cartella" | "Filtrar por carpeta";
    FOLDER_TEXT: "The count includes subfolders. The search terms of the collection still apply." | "Die Anzahl schließt Unterordner ein. Die Suchbegriffe der Sammlung gelten weiter." | "Le décompte inclut les sous-dossiers. Les termes de recherche de la collection restent actifs." | "Il conteggio include le sottocartelle. I termini di ricerca della raccolta restano attivi." | "El recuento incluye las subcarpetas. Se mantienen los términos de búsqueda de la colección.";
    FOLDER_SEARCH: "Search for a folder" | "Ordner suchen" | "Rechercher un dossier" | "Cerca una cartella" | "Buscar una carpeta";
    FOLDER_NONE: "No matching folders" | "Keine passenden Ordner" | "Aucun dossier correspondant" | "Nessuna cartella corrispondente" | "No hay carpetas que coincidan";
    FOLDER_SHOW: "Show files" | "Dateien anzeigen" | "Afficher les fichiers" | "Mostra file" | "Mostrar archivos";

    // Diálogos comunes
    CLOSE_TIP: "Close   ·   Esc" | "Schließen   ·   Esc" | "Fermer   ·   Échap" | "Chiudi   ·   Esc" | "Cerrar   ·   Esc";
    FAILED: "Could not complete" | "Nicht abgeschlossen" | "Opération impossible" | "Operazione non riuscita" | "No se pudo completar";
    BACK: "Back" | "Zurück" | "Retour" | "Indietro" | "Volver";
    DONE: "Done" | "Fertig" | "Terminé" | "Fatto" | "Listo";
    YES: "Yes" | "Ja" | "Oui" | "Sì" | "Sí";
    NO: "No" | "Nein" | "Non" | "No" | "No";
    CONTINUE: "Continue" | "Fortfahren" | "Continuer" | "Continua" | "Continuar";
    CANCEL: "Cancel" | "Abbrechen" | "Annuler" | "Annulla" | "Cancelar";
    PICK_ARCHIVE: "Open archive" | "Archiv öffnen" | "Ouvrir une archive" | "Apri archivio" | "Abrir archivo";
    PICK_CHECK: "Verify archive" | "Archiv prüfen" | "Vérifier une archive" | "Verifica archivio" | "Verificar archivo";
    PICK_FOLDERS: "Add folders" | "Ordner hinzufügen" | "Ajouter des dossiers" | "Aggiungi cartelle" | "Añadir carpetas";
    PICK_FILES: "Add photos and files" | "Fotos und Dateien hinzufügen" | "Ajouter des photos et des fichiers" | "Aggiungi foto e file" | "Añadir fotos y archivos";
    PICK_EXTRACT: "Extract into this folder without overwriting files" | "In diesen Ordner entpacken, ohne Dateien zu überschreiben" | "Extraire dans ce dossier sans écraser de fichiers" | "Estrai in questa cartella senza sovrascrivere file" | "Extraer en esta carpeta sin sobrescribir archivos";
    PICK_COPIES: "Destination for the JPG copies. Files are never overwritten." | "Ziel für die JPG-Kopien. Dateien werden nicht überschrieben." | "Destination des copies JPG. Aucun fichier n’est écrasé." | "Destinazione delle copie JPG. I file non vengono sovrascritti." | "Destino de las copias JPG. No se sobrescriben archivos.";
    PICK_BATCHES: "Folder for the batches. Files are never overwritten." | "Ordner für die Teile. Dateien werden nicht überschrieben." | "Dossier pour les lots. Aucun fichier n’est écrasé." | "Cartella per i lotti. I file non vengono sovrascritti." | "Carpeta para los lotes de Photo Cold Storage. No se sobrescriben archivos.";
    PICK_COMPARE: "Choose the folder that matches the root of the archive" | "Wähle den Ordner, der der Wurzel des Archivs entspricht" | "Choisissez le dossier qui correspond à la racine de l’archive" | "Scegli la cartella che corrisponde alla radice dell’archivio" | "Elige la carpeta que corresponda a la raíz del archivo";
    SAVE_ARCHIVE: "Create a Photo Cold Storage archive" | "Photo-Cold-Storage-Archiv erstellen" | "Créer une archive Photo Cold Storage" | "Crea un archivio Photo Cold Storage" | "Crear archivo de Photo Cold Storage";
    SAVE_HTML: "Save offline gallery" | "Offline-Galerie speichern" | "Enregistrer la galerie hors ligne" | "Salva galleria offline" | "Guardar galería sin conexión";
    SAVE_HTML_PLAIN: "Export names and thumbnails to unencrypted HTML" | "Namen und Miniaturbilder als unverschlüsseltes HTML exportieren" | "Exporter noms et miniatures en HTML non chiffré" | "Esporta nomi e miniature in HTML non cifrato" | "Exportar nombres y miniaturas a HTML sin cifrar";
    HTML_NAME: "{0} - gallery" | "{0} - Galerie" | "{0} - galerie" | "{0} - galleria" | "{0} - galería";
    KIND_PCS: "Photo Cold Storage archives" | "Photo-Cold-Storage-Archive" | "Archives Photo Cold Storage" | "Archivi Photo Cold Storage" | "Archivos de Photo Cold Storage";
    KIND_JPEG: "JPEG photos" | "JPEG-Fotos" | "Photos JPEG" | "Foto JPEG" | "Fotografías JPEG";
    KIND_MEDIA: "Photos and videos" | "Fotos und Videos" | "Photos et vidéos" | "Foto e video" | "Fotos y vídeos";
    KIND_ALL: "All files" | "Alle Dateien" | "Tous les fichiers" | "Tutti i file" | "Todos los archivos";
    KIND_HTML: "HTML page" | "HTML-Seite" | "Page HTML" | "Pagina HTML" | "Página HTML";
    COPIES_TEXT: "Creates smaller JPEG copies with the same metadata. Re-encoding is lossy and leaves the originals where they are." | "Erstellt kleinere JPEG-Kopien mit denselben Metadaten. Das Neukodieren ist verlustbehaftet, die Originale bleiben an ihrem Platz." | "Crée des copies JPEG plus petites avec les mêmes métadonnées. Le réencodage entraîne une perte et laisse les originaux à leur place." | "Crea copie JPEG più piccole con gli stessi metadati. La ricodifica comporta una perdita e lascia gli originali al loro posto." | "Crea copias JPEG más pequeñas con los mismos metadatos. La recodificación tiene pérdida y deja los originales en su sitio.";
    CHOOSE_PHOTOS: "Choose photos" | "Fotos wählen" | "Choisir des photos" | "Scegli foto" | "Elegir fotos";

    // Ajustes
    LANGUAGE: "Language" | "Sprache" | "Langue" | "Lingua" | "Idioma";
    LANGUAGE_AUTO: "System ({0})" | "System ({0})" | "Système ({0})" | "Sistema ({0})" | "Sistema ({0})";
    SET_PREVIEW: "Save thumbnails" | "Miniaturbilder speichern" | "Enregistrer les miniatures" | "Salva miniature" | "Guardar miniaturas";
    SET_PREVIEW_TIP: "Lets you browse the photos without extracting the archive." | "So kannst du die Fotos ansehen, ohne das Archiv zu entpacken." | "Permet de parcourir les photos sans extraire l’archive." | "Permette di sfogliare le foto senza estrarre l’archivio." | "Permite explorar las fotos sin extraer el archivo.";
    SET_EMBED: "Always include the networks" | "Netze immer beilegen" | "Toujours inclure les réseaux" | "Includi sempre le reti" | "Incluir siempre las redes";
    SET_EMBED_TIP: "The app already has them. Turn this on to keep a copy in every archive too." | "Die App bringt sie bereits mit. Aktiviere dies, um zusätzlich eine Kopie in jedem Archiv zu speichern." | "L’application les contient déjà. Activez pour en garder aussi une copie dans chaque archive." | "L’app le contiene già. Attiva per salvarne una copia anche in ogni archivio." | "La aplicación ya las lleva. Actívalo para guardar también una copia en cada archivo.";
    SET_IGNORE: "Skip compressed files when adding folders" | "Komprimierte Dateien beim Hinzufügen von Ordnern auslassen" | "Ignorer les fichiers compressés en ajoutant des dossiers" | "Ignora i file compressi quando aggiungi cartelle" | "Omitir archivos comprimidos al añadir carpetas";
    SET_IGNORE_TIP: "Leaves out .rar, .zip, .7z and .pcs. You can add them separately." | "Lässt .rar, .zip, .7z und .pcs aus. Du kannst sie einzeln hinzufügen." | "Laisse de côté .rar, .zip, .7z et .pcs. Vous pouvez les ajouter séparément." | "Esclude .rar, .zip, .7z e .pcs. Puoi aggiungerli separatamente." | "Evita incluir .rar, .zip, .7z, .pcs. Puedes añadirlos por separado.";
    SET_REMEMBER: "Remember recent archives" | "Zuletzt verwendete Archive merken" | "Mémoriser les archives récentes" | "Ricorda gli archivi recenti" | "Recordar los archivos recientes";
    SET_ICON: "Show the .pcs icon in Explorer" | ".pcs-Symbol im Explorer anzeigen" | "Afficher l’icône .pcs dans l’Explorateur" | "Mostra l’icona .pcs in Esplora file" | "Mostrar el icono de .pcs en el Explorador";
    SET_MENU: "Add to the Explorer menu" | "In das Explorer-Menü einbinden" | "Intégrer au menu de l’Explorateur" | "Integra nel menu di Esplora file" | "Integrar en el menú del Explorador";
    EXPLORER_NOTE: "Explorer changes apply immediately." | "Änderungen am Explorer gelten sofort." | "Les changements de l’Explorateur s’appliquent aussitôt." | "Le modifiche a Esplora file si applicano subito." | "Los cambios del Explorador se aplican al instante.";
    ICON_ON: ".pcs icon turned on." | ".pcs-Symbol aktiviert." | "Icône .pcs activée." | "Icona .pcs attivata." | "Icono de .pcs activado.";
    ICON_OFF: ".pcs icon turned off." | ".pcs-Symbol deaktiviert." | "Icône .pcs désactivée." | "Icona .pcs disattivata." | "Icono de .pcs desactivado.";
    MENU_ON: "Menu active for a folder, one or more JPEG photos, or a .pcs." | "Menü aktiv für einen Ordner, ein oder mehrere JPEG-Fotos oder ein .pcs." | "Menu actif pour un dossier, une ou plusieurs photos JPEG ou un .pcs." | "Menu attivo per una cartella, una o più foto JPEG o un .pcs." | "Menú activo para una carpeta, una o varias fotos JPEG o un .pcs.";
    MENU_OFF: "Explorer menu turned off." | "Explorer-Menü deaktiviert." | "Menu de l’Explorateur désactivé." | "Menu di Esplora file disattivato." | "Menú del Explorador desactivado.";
    CHANGE_FAILED: "The change could not be applied. {0}" | "Die Änderung konnte nicht angewendet werden. {0}" | "La modification n’a pas pu être appliquée. {0}" | "Impossibile applicare la modifica. {0}" | "No se pudo aplicar el cambio. {0}";
    WIN11_ADD: "Add to the main Windows 11 menu…" | "Zum Hauptmenü von Windows 11 hinzufügen…" | "Ajouter au menu principal de Windows 11…" | "Aggiungi al menu principale di Windows 11…" | "Añadir al menú principal de Windows 11…";
    WIN11_UPDATE: "Update the Windows 11 menu…" | "Windows-11-Menü aktualisieren…" | "Mettre à jour le menu de Windows 11…" | "Aggiorna il menu di Windows 11…" | "Actualizar el menú de Windows 11…";
    WIN11_NEEDS: "Turn on the integration to use the Windows 11 context menu." | "Aktiviere die Einbindung, um das Kontextmenü von Windows 11 zu nutzen." | "Activez l’intégration pour utiliser le menu contextuel de Windows 11." | "Attiva l’integrazione per usare il menu contestuale di Windows 11." | "Activa la integración para usar el menú contextual de Windows 11.";
    WIN11_READY: "The main menu extension is installed." | "Die Erweiterung für das Hauptmenü ist installiert." | "L’extension du menu principal est installée." | "L’estensione del menu principale è installata." | "La extensión del menú principal está instalada.";
    WIN11_OLD: "Update the extension to select several photos in the main menu." | "Aktualisiere die Erweiterung, um mehrere Fotos im Hauptmenü auszuwählen." | "Mettez l’extension à jour pour sélectionner plusieurs photos dans le menu principal." | "Aggiorna l’estensione per selezionare più foto nel menu principale." | "Actualiza la extensión para seleccionar varias fotos en el menú principal.";
    WIN11_CLASSIC: "Available under “Show more options”. The direct entry needs an installation." | "Verfügbar unter „Weitere Optionen anzeigen“. Der direkte Eintrag erfordert eine Installation." | "Disponible dans « Afficher plus d’options ». L’accès direct demande une installation." | "Disponibile in «Mostra altre opzioni». L’accesso diretto richiede un’installazione." | "Disponible en «Mostrar más opciones». El acceso directo requiere una instalación.";
    WIN11_TITLE: "Install Explorer extension" | "Explorer-Erweiterung installieren" | "Installer l’extension de l’Explorateur" | "Installa l’estensione di Esplora file" | "Instalar extensión del Explorador";
    WIN11_ASK: "The local Photo Cold Storage extension for the main Windows 11 menu will be installed. The MSIX package is not signed. Windows will ask for administrator permission and the installation may affect other accounts on this computer.\n\nIt only shows up in accounts that turn the integration on. Continue?" | "Die lokale Photo-Cold-Storage-Erweiterung für das Hauptmenü von Windows 11 wird installiert. Das MSIX-Paket ist nicht signiert. Windows fragt nach Administratorrechten, und die Installation kann andere Konten dieses Computers betreffen.\n\nSie erscheint nur in Konten, die die Einbindung aktivieren. Fortfahren?" | "L’extension locale de Photo Cold Storage pour le menu principal de Windows 11 va être installée. Le paquet MSIX n’est pas signé. Windows demandera des droits d’administrateur et l’installation peut concerner d’autres comptes de l’ordinateur.\n\nElle n’apparaît que dans les comptes qui activent l’intégration. Continuer ?" | "Verrà installata l’estensione locale di Photo Cold Storage per il menu principale di Windows 11. Il pacchetto MSIX non è firmato. Windows chiederà i permessi di amministratore e l’installazione può riguardare altri account del computer.\n\nCompare solo negli account che attivano l’integrazione. Continuare?" | "Se instalará la extensión local de Photo Cold Storage para el menú principal de Windows 11. El paquete MSIX no está firmado. Windows pedirá permisos de administrador y la instalación puede afectar a otras cuentas del equipo.\n\nSolo aparece en las cuentas que activen la integración. ¿Continuar?";
    WIN11_WORKING: "Registering the menu in Windows…" | "Menü wird in Windows registriert…" | "Enregistrement du menu dans Windows…" | "Registrazione del menu in Windows…" | "Registrando el menú en Windows…";
    WIN11_DONE: "Extension installed. If it doesn’t show up yet, sign in again." | "Erweiterung installiert. Falls sie noch nicht erscheint, melde dich neu an." | "Extension installée. Si elle n’apparaît pas encore, rouvrez votre session." | "Estensione installata. Se non compare ancora, accedi di nuovo." | "Extensión instalada. Si aún no aparece, vuelve a iniciar sesión.";
    WIN11_DECLINED: "Installation cancelled. The classic menu is still available." | "Installation abgebrochen. Das klassische Menü bleibt verfügbar." | "Installation annulée. Le menu classique reste disponible." | "Installazione annullata. Il menu classico resta disponibile." | "Instalación cancelada. El menú clásico sigue disponible.";
    WIN11_FAILED: "Windows did not register the extension for this account. The classic menu is still available." | "Windows hat die Erweiterung für dieses Konto nicht registriert. Das klassische Menü bleibt verfügbar." | "Windows n’a pas enregistré l’extension pour ce compte. Le menu classique reste disponible." | "Windows non ha registrato l’estensione per questo account. Il menu classico resta disponibile." | "Windows no registró la extensión para esta cuenta. El menú clásico sigue disponible.";
    REG_TAKEN_ICON: "Another program already has an association or icon for .pcs files." | "Ein anderes Programm hat bereits eine Zuordnung oder ein Symbol für .pcs-Dateien." | "Un autre programme a déjà une association ou une icône pour les fichiers .pcs." | "Un altro programma ha già un’associazione o un’icona per i file .pcs." | "La extensión .pcs ya tiene una asociación o un icono de otro programa.";
    REG_TAKEN_MENU: "Explorer already has another entry with the same identifier." | "Im Explorer gibt es bereits einen anderen Eintrag mit derselben Kennung." | "L’Explorateur contient déjà une autre entrée avec le même identifiant." | "In Esplora file esiste già un’altra voce con lo stesso identificatore." | "Existe otra entrada del Explorador con el mismo identificador.";
    REG_NOT_CONFIRMED: "Windows did not confirm the change." | "Windows hat die Änderung nicht bestätigt." | "Windows n’a pas confirmé la modification." | "Windows non ha confermato la modifica." | "Windows no confirmó el cambio.";
    MENU_UPGRADE_FAILED: "The Explorer menu could not be updated. {0}" | "Das Explorer-Menü konnte nicht aktualisiert werden. {0}" | "Le menu de l’Explorateur n’a pas pu être mis à jour. {0}" | "Impossibile aggiornare il menu di Esplora file. {0}" | "No se pudo actualizar el menú. {0}";
    SHELL_OPEN: "Open with Photo Cold Storage" | "Mit Photo Cold Storage öffnen" | "Ouvrir avec Photo Cold Storage" | "Apri con Photo Cold Storage" | "Abrir con Photo Cold Storage";
    SHELL_COMPRESS: "Compress with Photo Cold Storage…" | "Mit Photo Cold Storage komprimieren…" | "Compresser avec Photo Cold Storage…" | "Comprimi con Photo Cold Storage…" | "Comprimir con Photo Cold Storage…";
    SELECTION_BAD: "The selection sent by Explorer is not valid." | "Die vom Explorer übergebene Auswahl ist ungültig." | "La sélection envoyée par l’Explorateur n’est pas valide." | "La selezione inviata da Esplora file non è valida." | "La selección del Explorador no es válida.";
    CPU_THREADS: "CPU threads" | "CPU-Threads" | "Threads du processeur" | "Thread della CPU" | "Hilos de CPU";
    CPU_TIP: "Use fewer threads to need less memory. All data is processed on this computer." | "Weniger Threads brauchen weniger Arbeitsspeicher. Alle Daten werden auf diesem Computer verarbeitet." | "Moins de threads consomment moins de mémoire. Toutes les données sont traitées sur cet ordinateur." | "Riduci i thread per usare meno memoria. Tutti i dati vengono elaborati su questo computer." | "Reduce los hilos para consumir menos memoria. Todos los datos se procesan en este equipo.";
    SAVE_SETTINGS: "Save settings" | "Einstellungen speichern" | "Enregistrer les réglages" | "Salva impostazioni" | "Guardar ajustes";

    // Contraseña
    PW_CREATE_TEXT: "Photos, names, metadata and thumbnails will be encrypted. Keep the password somewhere safe. If you forget it, the archive cannot be opened." | "Fotos, Namen, Metadaten und Miniaturbilder werden verschlüsselt. Bewahre das Passwort sicher auf. Ohne es lässt sich das Archiv nicht öffnen." | "Les photos, les noms, les métadonnées et les miniatures seront chiffrés. Gardez le mot de passe en lieu sûr. Si vous l’oubliez, l’archive ne pourra plus être ouverte." | "Foto, nomi, metadati e miniature verranno cifrati. Conserva la password in un luogo sicuro. Se la dimentichi, non potrai aprire l’archivio." | "Se cifrarán las fotos, los nombres, los metadatos y las miniaturas. Guarda la contraseña en un lugar seguro. Si la olvidas, no podrás abrir el archivo.";
    PW_OPEN_TITLE: "Protected archive" | "Geschütztes Archiv" | "Archive protégée" | "Archivio protetto" | "Archivo protegido";
    PASSWORD: "Password" | "Passwort" | "Mot de passe" | "Password" | "Contraseña";
    PASSWORD_AGAIN: "Repeat password" | "Passwort wiederholen" | "Répéter le mot de passe" | "Ripeti password" | "Repetir contraseña";
    PW_WRONG: "Wrong password or damaged archive. Try again." | "Falsches Passwort oder beschädigtes Archiv. Versuche es erneut." | "Mot de passe incorrect ou archive endommagée. Réessayez." | "Password errata o archivio danneggiato. Riprova." | "Contraseña incorrecta o archivo dañado. Vuelve a intentarlo.";
    PW_NOTE: "Going back to Home closes the archive." | "Bei der Rückkehr zur Startseite wird das Archiv geschlossen." | "Le retour à l’accueil ferme l’archive." | "Tornando alla Home l’archivio viene chiuso." | "Al volver a Inicio se cerrará el archivo.";
    PW_EMPTY: "Type a password." | "Gib ein Passwort ein." | "Saisissez un mot de passe." | "Scrivi una password." | "Escribe una contraseña.";
    PW_DIFFERENT: "The passwords don’t match." | "Die Passwörter stimmen nicht überein." | "Les mots de passe ne correspondent pas." | "Le password non coincidono." | "Las contraseñas no coinciden.";
    PW_CREATE: "Encrypt and create" | "Verschlüsseln und erstellen" | "Chiffrer et créer" | "Cifra e crea" | "Cifrar y crear";
    PW_OPEN: "Unlock" | "Entsperren" | "Déverrouiller" | "Sblocca" | "Desbloquear";

    // Lotes
    BATCH_PREFIX: "Batch" | "Teil" | "Lot" | "Lotto" | "Lote";
    BATCH_TITLE: "Create in batches" | "In Teilen erstellen" | "Créer par lots" | "Crea a lotti" | "Crear por lotes";
    BATCH_TEXT: "Files are sorted by path and saved in several independent .pcs archives. Each batch can be opened and recovered on its own." | "Die Dateien werden nach Pfad sortiert und in mehreren unabhängigen .pcs-Archiven gespeichert. Jeder Teil lässt sich einzeln öffnen und wiederherstellen." | "Les fichiers sont triés par chemin et enregistrés dans plusieurs .pcs indépendants. Chaque lot peut être ouvert et récupéré séparément." | "I file vengono ordinati per percorso e salvati in più .pcs indipendenti. Ogni lotto può essere aperto e recuperato separatamente." | "Se ordenan los archivos por ruta y se guardan en varios .pcs independientes. Puedes abrir y recuperar cada lote por separado.";
    QUICK_CHECK: "Quick check" | "Schnellprüfung" | "Contrôle rapide" | "Controllo rapido" | "Comprobación rápida";
    BATCH_SIZE: "Files per batch" | "Dateien pro Teil" | "Fichiers par lot" | "File per lotto" | "Archivos por lote";
    BATCH_COUNT: "{0}   ·   {1} in the last one" | "{0}   ·   {1} im letzten" | "{0}   ·   {1} dans le dernier" | "{0}   ·   {1} nell’ultimo" | "{0}   ·   {1} en el último";
    BATCH_LARGEST: "The largest batch holds {0} before compression." | "Der größte Teil umfasst {0} vor der Komprimierung." | "Le plus grand lot réunit {0} avant compression." | "Il lotto più grande contiene {0} prima della compressione." | "El lote más grande reúne {0} antes de comprimir.";
    BATCH_NOTE_1: "The files are named {0}, {1} and so on. Each batch has its own index and models, which can increase the total size." | "Die Dateien heißen {0}, {1} usw. Jeder Teil hat einen eigenen Index und eigene Modelle, was die Gesamtgröße erhöhen kann." | "Les fichiers s’appellent {0}, {1}, etc. Chaque lot a son propre index et ses modèles, ce qui peut augmenter la taille totale." | "I file si chiamano {0}, {1} e così via. Ogni lotto ha il proprio indice e i propri modelli, il che può aumentare la dimensione totale." | "Se crean {0}, {1} y así sucesivamente. Cada lote tiene su propio índice y modelos, lo que puede aumentar el tamaño final.";
    BATCH_NOTE_2: "To continue later, choose the same folder and the same settings. Existing batches and their originals are checked before saving the remaining ones." | "Um später weiterzumachen, wähle denselben Ordner und dieselben Einstellungen. Vorhandene Teile und ihre Originale werden geprüft, bevor die übrigen gespeichert werden." | "Pour continuer, choisissez le même dossier et les mêmes réglages. Les lots existants et leurs originaux sont vérifiés avant d’enregistrer les suivants." | "Per continuare, scegli la stessa cartella e le stesse impostazioni. I lotti esistenti e i loro originali vengono controllati prima di salvare quelli mancanti." | "Para continuar, elige la misma carpeta y los mismos ajustes. Se comprobarán los lotes existentes y sus originales antes de guardar los pendientes.";
    BATCH_PASSWORD: "The same password is used for every batch." | "Für alle Teile gilt dasselbe Passwort." | "Le même mot de passe sera utilisé pour tous les lots." | "Verrà usata la stessa password per tutti i lotti." | "Se usará la misma contraseña para todos los lotes.";
    BATCH_LOSSY: "JPGs are re-encoded with loss. Metadata is kept. Extracting gives you the re-encoded copies." | "JPG werden verlustbehaftet neu kodiert. Metadaten bleiben erhalten. Beim Entpacken erhältst du die neu kodierten Kopien." | "JPG réencodés avec perte. Les métadonnées sont conservées. L’extraction donne les copies réencodées." | "JPG ricodificati con perdita. I metadati vengono mantenuti. Estraendo otterrai le copie ricodificate." | "JPG recodificados con pérdida. Se conservan los metadatos. Al extraer obtendrás las copias recodificadas.";
    BATCH_GO: "Choose folder for the batches…" | "Ordner für die Teile wählen…" | "Choisir le dossier des lots…" | "Scegli la cartella per i lotti…" | "Elegir carpeta para los lotes…";
    BATCH_GO_LOSSY: "Choose folder for the re-encoded batches…" | "Ordner für die neu kodierten Teile wählen…" | "Choisir le dossier des lots réencodés…" | "Scegli la cartella per i lotti ricodificati…" | "Elegir carpeta para los lotes recodificados…";
    BATCH_RANGE: "Enter a number between 1 and {0}." | "Gib eine Zahl zwischen 1 und {0} ein." | "Saisissez un nombre entre 1 et {0}." | "Inserisci un numero tra 1 e {0}." | "Introduce un número entre 1 y {0}.";
    BATCH_ONE: "Use one file per batch." | "Verwende eine Datei pro Teil." | "Utilisez un fichier par lot." | "Usa un file per lotto." | "Usa un archivo por lote.";
    BATCH_SINGLE: "For a single archive, use “Create archive”." | "Für ein einzelnes Archiv nutze „Archiv erstellen“." | "Pour une seule archive, utilisez « Créer l’archive »." | "Per un unico archivio usa «Crea archivio»." | "Para un único archivo, usa «Crear archivo».";

    // Espacio
    SPACE_TITLE: "Check the space at the destination" | "Speicherplatz am Ziel prüfen" | "Vérifier l’espace de destination" | "Controlla lo spazio di destinazione" | "Revisar el espacio de destino";
    SPACE_NUMBERS: "{0} free   ·   {1} of content" | "{0} frei   ·   {1} Inhalt" | "{0} libres   ·   {1} de contenu" | "{0} liberi   ·   {1} di contenuto" | "{0} libres   ·   {1} de contenido";
    SPACE_FAT: "This FAT32 drive does not allow files of 4 GiB or more." | "Dieses FAT32-Laufwerk erlaubt keine Dateien ab 4 GiB." | "Ce volume FAT32 n’accepte pas les fichiers de 4 Gio ou plus." | "Questa unità FAT32 non consente file da 4 GiB o più." | "Esta unidad FAT32 no permite un archivo de 4 GiB o más.";
    SPACE_CREATE: "The final size depends on the compression. The temporary file also needs room until the operation finishes." | "Die endgültige Größe hängt von der Komprimierung ab. Auch die temporäre Datei braucht Platz, bis der Vorgang abgeschlossen ist." | "La taille finale dépend de la compression. Le fichier temporaire a aussi besoin de place jusqu’à la fin de l’opération." | "La dimensione finale dipende dalla compressione. Anche il file temporaneo richiede spazio fino al termine dell’operazione." | "El tamaño final depende de la compresión. El archivo temporal también necesita espacio hasta que se complete la operación.";
    SPACE_BATCHES: "Each batch creates an independent archive. You can lower the number of photos per batch. Finished batches are kept." | "Jeder Teil ergibt ein unabhängiges Archiv. Du kannst die Anzahl der Fotos pro Teil verringern. Fertige Teile bleiben erhalten." | "Chaque lot crée une archive indépendante. Vous pouvez réduire le nombre de photos par lot. Les lots terminés sont conservés." | "Ogni lotto crea un archivio indipendente. Puoi ridurre il numero di foto per lotto. I lotti completati vengono conservati." | "Cada lote crea un archivo independiente. Puedes reducir el número de fotos por lote. Los lotes terminados se conservan.";
    SPACE_COPIES: "The copies may take less room. If space runs out, finished copies are kept." | "Die Kopien brauchen eventuell weniger Platz. Reicht der Speicher nicht, bleiben fertige Kopien erhalten." | "Les copies peuvent prendre moins de place. Si l’espace vient à manquer, les copies terminées sont conservées." | "Le copie possono occupare meno spazio. Se lo spazio si esaurisce, le copie completate vengono conservate." | "Las copias pueden ocupar menos. Si se agota el espacio, las copias terminadas se conservan.";
    SPACE_EXTRACT: "If you had already extracted part of the content, only what is missing will be written. Files are never overwritten." | "Falls ein Teil bereits entpackt ist, wird nur das Fehlende geschrieben. Dateien werden nie überschrieben." | "Si une partie du contenu a déjà été extraite, seul ce qui manque sera écrit. Aucun fichier n’est écrasé." | "Se avevi già estratto parte del contenuto, verrà scritto solo ciò che manca. I file non vengono mai sovrascritti." | "Si ya habías extraído parte del contenido, solo se escribirá lo que falte. Photo Cold Storage no sobrescribe archivos.";
    SPACE_CHANGE: "Change destination" | "Ziel ändern" | "Changer de destination" | "Cambia destinazione" | "Cambiar destino";
    SPACE_GO: "Continue here" | "Hier fortfahren" | "Continuer ici" | "Continua qui" | "Continuar aquí";

    // Verificar
    VERIFY_TITLE: "Verify integrity" | "Integrität prüfen" | "Vérifier l’intégrité" | "Verifica integrità" | "Verificar integridad";
    VERIFY_QUICK: "The quick check reads every block and detects changes in the compressed archive." | "Die Schnellprüfung liest alle Blöcke und erkennt Änderungen am komprimierten Archiv." | "Le contrôle rapide lit tous les blocs et détecte les changements dans l’archive compressée." | "Il controllo rapido legge tutti i blocchi e rileva le modifiche nell’archivio compresso." | "La comprobación rápida lee todos los bloques y detecta cambios en el archivo comprimido.";
    VERIFY_FULL_TEXT: "The full verification rebuilds the content in memory and compares it with its BLAKE3 fingerprints. No photos are written to disk." | "Die vollständige Prüfung stellt den Inhalt im Speicher wieder her und vergleicht ihn mit den BLAKE3-Prüfsummen. Es werden keine Fotos auf die Festplatte geschrieben." | "La vérification complète reconstruit le contenu en mémoire et le compare aux empreintes BLAKE3. Aucune photo n’est écrite sur le disque." | "La verifica completa ricostruisce il contenuto in memoria e lo confronta con le impronte BLAKE3. Non scrive foto su disco." | "La verificación completa reconstruye el contenido en memoria y lo compara con las huellas BLAKE3. No escribe fotos en disco.";
    VERIFY_FULL: "Full verification" | "Vollständige Prüfung" | "Vérification complète" | "Verifica completa" | "Verificación completa";

    // Progreso
    PAUSE: "Pause" | "Pause" | "Pause" | "Pausa" | "Pausar";
    RESUME: "Resume" | "Fortsetzen" | "Reprendre" | "Riprendi" | "Reanudar";
    PAUSED: "Paused" | "Pausiert" | "En pause" | "In pausa" | "En pausa";
    CANCELING: "Cancelling…" | "Wird abgebrochen…" | "Annulation…" | "Annullamento…" | "Cancelando…";
    CANCEL_WAIT: "Waiting for the blocks in progress to finish." | "Die laufenden Blöcke werden noch beendet." | "En attente de la fin des blocs en cours." | "In attesa che terminino i blocchi in corso." | "Esperando a que terminen los bloques en curso.";
    CANCELED: "Operation cancelled" | "Vorgang abgebrochen" | "Opération annulée" | "Operazione annullata" | "Operación cancelada";
    ELAPSED: "{0} elapsed" | "{0} vergangen" | "{0} écoulées" | "{0} trascorsi" | "{0} transcurridos";
    REMAINING: "   ·   this step ≈ {0} left" | "   ·   Schritt ≈ noch {0}" | "   ·   étape ≈ {0} restantes" | "   ·   fase ≈ {0} rimanenti" | "   ·   etapa ≈ {0} restantes";
    READING_TITLE: "Reading selection" | "Auswahl wird gelesen" | "Lecture de la sélection" | "Lettura della selezione" | "Leyendo selección";
    READING_TEXT: "Looking for files and subfolders…" | "Dateien und Unterordner werden gesucht…" | "Recherche de fichiers et de sous-dossiers…" | "Ricerca di file e sottocartelle…" | "Buscando archivos y subcarpetas…";
    OPENING_TITLE: "Opening archive" | "Archiv wird geöffnet" | "Ouverture de l’archive" | "Apertura dell’archivio" | "Abriendo archivo";
    OPENING_TEXT: "Reading the index and thumbnails…" | "Index und Miniaturbilder werden gelesen…" | "Lecture de l’index et des miniatures…" | "Lettura dell’indice e delle miniature…" | "Leyendo el índice y las miniaturas…";
    CREATING: "Creating archive" | "Archiv wird erstellt" | "Création de l’archive" | "Creazione dell’archivio" | "Creando archivo";
    CREATING_BATCHES: "Preparing the batches" | "Teile werden vorbereitet" | "Préparation des lots" | "Preparazione dei lotti" | "Preparando los lotes";
    EXTRACTING: "Extracting files" | "Dateien werden entpackt" | "Extraction des fichiers" | "Estrazione dei file" | "Extrayendo archivos";
    EXPORTING: "Exporting gallery" | "Galerie wird exportiert" | "Exportation de la galerie" | "Esportazione della galleria" | "Exportando galería";
    SAVING_COPIES: "Saving re-encoded copies" | "Neu kodierte Kopien werden gespeichert" | "Enregistrement des copies réencodées" | "Salvataggio delle copie ricodificate" | "Guardando copias recodificadas";
    PREPARING: "Preparing the operation…" | "Vorgang wird vorbereitet…" | "Préparation de l’opération…" | "Preparazione dell’operazione…" | "Preparando la operación…";
    BATCH_OF: "Batch {0} of {1}" | "Teil {0} von {1}" | "Lot {0} sur {1}" | "Lotto {0} di {1}" | "Lote {0} de {1}";
    STEP_SOURCES: "Comparing this batch with its originals…" | "Dieser Teil wird mit seinen Originalen verglichen…" | "Comparaison de ce lot avec ses originaux…" | "Confronto di questo lotto con i suoi originali…" | "Comparando este lote con sus originales…";
    STEP_BATCH_BLOCKS: "Checking all the blocks of the batch…" | "Alle Blöcke des Teils werden geprüft…" | "Contrôle de tous les blocs du lot…" | "Controllo di tutti i blocchi del lotto…" | "Comprobando todos los bloques del lote…";
    STEP_BATCH_VERIFY: "Full verification of the batch…" | "Vollständige Prüfung des Teils…" | "Vérification complète du lot…" | "Verifica completa del lotto…" | "Verificación completa del lote…";
    STEP_ANALYSE: "Analysing the originals and looking for duplicates…" | "Originale werden analysiert und Duplikate gesucht…" | "Analyse des originaux et recherche de doublons…" | "Analisi degli originali e ricerca di duplicati…" | "Analizando los originales y detectando duplicados…";
    ARCHIVE_CREATED: "Archive created" | "Archiv erstellt" | "Archive créée" | "Archivio creato" | "Archivo creado";
    STEP_BLOCKS: "Checking the blocks…" | "Blöcke werden geprüft…" | "Contrôle des blocs…" | "Controllo dei blocchi…" | "Comprobando los bloques…";
    STEP_DESTINATION: "Checking {0} at the destination…" | "{0} am Ziel werden geprüft…" | "Contrôle de {0} à destination…" | "Controllo di {0} nella destinazione…" | "Comprobando {0} en el destino…";
    STEP_HASHES: "Comparing the fingerprints of the blocks…" | "Prüfsummen der Blöcke werden verglichen…" | "Comparaison des empreintes des blocs…" | "Confronto delle impronte dei blocchi…" | "Comparando las huellas de los bloques…";
    STEP_REBUILD: "Rebuilding the content in memory…" | "Inhalt wird im Speicher wiederhergestellt…" | "Reconstruction du contenu en mémoire…" | "Ricostruzione del contenuto in memoria…" | "Reconstruyendo el contenido en memoria…";
    STEP_RESTORE: "Restoring and verifying the files…" | "Dateien werden wiederhergestellt und geprüft…" | "Restauration et vérification des fichiers…" | "Ripristino e verifica dei file…" | "Restaurando y verificando los archivos…";
    STEP_RESTORE_SOME: "Restoring the selection and what it depends on…" | "Auswahl und ihre Abhängigkeiten werden wiederhergestellt…" | "Restauration de la sélection et de ses dépendances…" | "Ripristino della selezione e delle sue dipendenze…" | "Restaurando la selección y sus dependencias…";
    STEP_RECODE: "Re-encoding without touching the originals…" | "Neu kodieren, ohne die Originale zu verändern…" | "Réencodage sans modifier les originaux…" | "Ricodifica senza modificare gli originali…" | "Recodificando sin modificar los originales…";
    JPEG_RECODED: "Re-encoded JPEG" | "JPEG neu kodiert" | "JPEG réencodé" | "JPEG ricodificato" | "JPEG recodificado";
    OF_DATA: "{0}  →  {1} of data" | "{0}  →  {1} Daten" | "{0}  →  {1} de données" | "{0}  →  {1} di dati" | "{0}  →  {1} de datos";
    STEP_CLOSING: "Saving thumbnails, models and index…" | "Miniaturbilder, Modelle und Index werden gespeichert…" | "Enregistrement des miniatures, des modèles et de l’index…" | "Salvataggio di miniature, modelli e indice…" | "Guardando miniaturas, modelos e índice…";
    BATCHES_KEPT: "Finished batches are kept. Choose the same folder to continue." | "Fertige Teile bleiben erhalten. Wähle denselben Ordner, um fortzufahren." | "Les lots terminés sont conservés. Choisissez le même dossier pour continuer." | "I lotti completati vengono conservati. Scegli la stessa cartella per continuare." | "Los lotes terminados se conservan. Elige la misma carpeta para continuar.";
    CREATED_UNCHECKED: "Archive created. Checking its blocks was cancelled." | "Archiv erstellt. Die Prüfung der Blöcke wurde abgebrochen." | "Archive créée. Le contrôle des blocs a été annulé." | "Archivio creato. Il controllo dei blocchi è stato annullato." | "Archivo creado. Se canceló la comprobación de los bloques.";
    CLOSE_TITLE: "Operation in progress" | "Vorgang läuft" | "Opération en cours" | "Operazione in corso" | "Operación en curso";
    CLOSE_ASK: "The operation in progress will be cancelled. Files already extracted are kept. Close Photo Cold Storage?" | "Der laufende Vorgang wird abgebrochen. Bereits entpackte Dateien bleiben erhalten. Photo Cold Storage schließen?" | "L’opération en cours sera annulée. Les fichiers déjà extraits seront conservés. Fermer Photo Cold Storage ?" | "L’operazione in corso verrà annullata. I file già estratti verranno conservati. Chiudere Photo Cold Storage?" | "Se cancelará la operación en curso. Los archivos que ya se hayan extraído se conservarán. ¿Cerrar Photo Cold Storage?";

    // Resultados
    R_CREATED: "Archive created and checked" | "Archiv erstellt und geprüft" | "Archive créée et contrôlée" | "Archivio creato e controllato" | "Archivo creado y comprobado";
    R_EXTRACTED: "Extraction complete" | "Entpacken abgeschlossen" | "Extraction terminée" | "Estrazione completata" | "Extracción completada";
    R_GALLERY: "Gallery saved" | "Galerie gespeichert" | "Galerie enregistrée" | "Galleria salvata" | "Galería guardada";
    R_FULL: "Full verification passed" | "Vollständige Prüfung bestanden" | "Vérification complète réussie" | "Verifica completa superata" | "Verificación completa superada";
    R_BLOCKS: "Blocks intact" | "Blöcke unversehrt" | "Blocs intacts" | "Blocchi intatti" | "Bloques intactos";
    R_COPIES: "Copies saved" | "Kopien gespeichert" | "Copies enregistrées" | "Copie salvate" | "Copias guardadas";
    R_BATCHES: "Batches complete" | "Teile abgeschlossen" | "Lots terminés" | "Lotti completati" | "Lotes completados";
    BLOCKS_CHECKED: "Blocks checked" | "Blöcke geprüft" | "Blocs contrôlés" | "Blocchi controllati" | "Bloques comprobados";
    NEW_EXISTING: "New  {0}   ·   Already verified at the destination  {1}" | "Neu  {0}   ·   Am Ziel bereits geprüft  {1}" | "Nouveaux  {0}   ·   Déjà vérifiés à destination  {1}" | "Nuovi  {0}   ·   Già verificati nella destinazione  {1}" | "Nuevos  {0}   ·   Ya verificados en destino  {1}";
    SAVED: "{0} saved" | "{0} gespart" | "{0} économisés" | "{0} risparmiati" | "{0} ahorrados";
    EXTRA: "{0} extra" | "{0} mehr" | "{0} en plus" | "{0} in più" | "{0} extra";
    NOTE_LOSSLESS: "Lossless. The originals stay where they are." | "Verlustfrei. Die Originale bleiben an ihrem Platz." | "Sans perte. Les originaux restent à leur place." | "Senza perdita. Gli originali restano al loro posto." | "Sin pérdida. Los originales se conservan en su ubicación.";
    NOTE_NONE: "No JPEG was re-encoded. Every file was kept unchanged." | "Kein JPEG wurde neu kodiert. Alle Dateien blieben unverändert." | "Aucun JPEG n’a été réencodé. Chaque fichier est resté inchangé." | "Nessun JPEG è stato ricodificato. Tutti i file sono rimasti invariati." | "No se recodificó ningún JPEG. Se conservó cada archivo sin cambios.";
    NOTE_ONE: "1 JPEG re-encoded." | "1 JPEG neu kodiert." | "1 JPEG réencodé." | "1 JPEG ricodificato." | "1 JPEG recodificado.";
    NOTE_MANY: "{0} JPEGs re-encoded." | "{0} JPEG neu kodiert." | "{0} JPEG réencodés." | "{0} JPEG ricodificati." | "{0} JPEG recodificados.";
    NOTE_REST: " The rest is kept unchanged." | " Der Rest bleibt unverändert." | " Le reste est conservé sans changement." | " Il resto resta invariato." | " El resto se conserva sin cambios.";
    FULL_OK: "The rebuilt content matches the fingerprints stored in the archive." | "Der wiederhergestellte Inhalt stimmt mit den Prüfsummen im Archiv überein." | "Le contenu reconstruit correspond aux empreintes enregistrées dans l’archive." | "Il contenuto ricostruito coincide con le impronte salvate nell’archivio." | "El contenido reconstruido coincide con las huellas guardadas en el archivo.";
    BLOCKS_OK: "The block checksums match. To validate the rebuilt content too, choose the full verification." | "Die Prüfsummen der Blöcke stimmen. Um auch die Wiederherstellung zu prüfen, wähle die vollständige Prüfung." | "Les sommes des blocs correspondent. Pour valider aussi la reconstruction, choisissez la vérification complète." | "Le somme dei blocchi coincidono. Per convalidare anche la ricostruzione scegli la verifica completa." | "Las sumas de los bloques coinciden. Para validar también la reconstrucción elige la verificación completa.";
    IN_TOTAL: "{0} in total" | "{0} insgesamt" | "{0} au total" | "{0} in totale" | "{0} en total";
    T_CREATE: "Creation" | "Erstellung" | "Création" | "Creazione" | "Creación";
    T_PREPARE: "Preparation and creation" | "Vorbereitung und Erstellung" | "Préparation et création" | "Preparazione e creazione" | "Preparación y creación";
    T_CHECKS: "Checks" | "Prüfungen" | "Contrôles" | "Controlli" | "Comprobaciones";
    OPEN_FIRST: "Open the first batch" | "Ersten Teil öffnen" | "Ouvrir le premier lot" | "Apri il primo lotto" | "Abrir el primer lote";
    REVEAL_WIN: "Show in Explorer" | "Im Explorer anzeigen" | "Afficher dans l’Explorateur" | "Mostra in Esplora file" | "Mostrar en el Explorador";
    REVEAL_MAC: "Show in Finder" | "Im Finder zeigen" | "Afficher dans le Finder" | "Mostra nel Finder" | "Mostrar en el Finder";
    REVEAL_OTHER: "Show in folder" | "Im Ordner anzeigen" | "Afficher dans le dossier" | "Mostra nella cartella" | "Mostrar en su carpeta";

    // Lectura de la selección
    NO_JPG: "No JPG files were found." | "Es wurden keine JPG-Dateien gefunden." | "Aucun fichier JPG trouvé." | "Nessun file JPG trovato." | "No se han encontrado archivos JPG.";
    NO_FILES: "There are no files to add. Check the import settings." | "Keine Dateien zum Hinzufügen. Prüfe die Importeinstellungen." | "Aucun fichier à ajouter. Vérifiez les réglages d’importation." | "Non ci sono file da aggiungere. Controlla le impostazioni di importazione." | "No hay archivos para añadir. Revisa los ajustes de importación.";
    SKIPPED_1: "1 item skipped by filter, type or link" | "1 Eintrag wegen Filter, Typ oder Verknüpfung ausgelassen" | "1 élément ignoré (filtre, type ou lien)" | "1 elemento ignorato per filtro, tipo o collegamento" | "1 entrada omitida por filtro, tipo o enlace";
    SKIPPED_N: "{0} items skipped by filter, type or link" | "{0} Einträge wegen Filter, Typ oder Verknüpfung ausgelassen" | "{0} éléments ignorés (filtre, type ou lien)" | "{0} elementi ignorati per filtro, tipo o collegamento" | "{0} entradas omitidas por filtro, tipo o enlace";
    RENAMED_1: "1 repeated name adjusted in the list only" | "1 doppelter Name nur in der Liste angepasst" | "1 nom répété ajusté dans la liste seulement" | "1 nome ripetuto modificato solo nell’elenco" | "1 nombre repetido ajustado solo en la lista";
    RENAMED_N: "{0} repeated names adjusted in the list only" | "{0} doppelte Namen nur in der Liste angepasst" | "{0} noms répétés ajustés dans la liste seulement" | "{0} nomi ripetuti modificati solo nell’elenco" | "{0} nombres repetidos ajustados solo en la lista";
    THUMBS_WARNING: "{0}. Try extracting the originals." | "{0}. Versuche, die Originale zu entpacken." | "{0}. Essayez d’extraire les originaux." | "{0}. Prova a estrarre gli originali." | "{0}. Prueba la extracción de los originales.";
    EXT_NEEDED: "Use the .pcs extension for the archive." | "Verwende die Endung .pcs für das Archiv." | "Utilisez l’extension .pcs pour l’archive." | "Usa l’estensione .pcs per l’archivio." | "Utiliza la extensión .pcs para el archivo.";
    EXISTS: "{0} already exists." | "{0} ist bereits vorhanden." | "{0} existe déjà." | "{0} esiste già." | "{0} ya existe.";

    // Comparación con una carpeta
    AUDIT_RUN: "Comparing the folder" | "Ordner wird verglichen" | "Comparaison du dossier" | "Confronto della cartella" | "Comparando la carpeta";
    AUDIT_STEP: "Reading the files and comparing their fingerprints with the index…" | "Dateien werden gelesen und ihre Prüfsummen mit dem Index verglichen…" | "Lecture des fichiers et comparaison de leurs empreintes avec l’index…" | "Lettura dei file e confronto delle impronte con l’indice…" | "Leyendo los archivos y comparando sus huellas con el índice…";
    AUDIT_TITLE: "Comparison with the folder" | "Vergleich mit dem Ordner" | "Comparaison avec le dossier" | "Confronto con la cartella" | "Comparación con la carpeta";
    AUDIT_SAME: "Everything matches" | "Alles stimmt überein" | "Tout correspond" | "Tutto coincide" | "Todo coincide";
    AUDIT_SAME_TEXT: "The contents and modification dates of the originals match." | "Inhalte und Änderungsdaten der Originale stimmen überein." | "Le contenu et les dates de modification des originaux correspondent." | "Contenuti e date di modifica degli originali coincidono." | "Coinciden los contenidos y las fechas de modificación de los originales.";
    AUDIT_KNOWN: "All the content is recognised" | "Der gesamte Inhalt wird erkannt" | "Tout le contenu est reconnu" | "Tutto il contenuto è riconosciuto" | "Se reconoce todo el contenido";
    AUDIT_KNOWN_TEXT: "Originals   {0}    ·    Re-encoded copies   {1}\nThe copies match the re-encoded version saved in Photo Cold Storage." | "Originale   {0}    ·    Neu kodierte Kopien   {1}\nDie Kopien stimmen mit der in Photo Cold Storage gespeicherten neu kodierten Fassung überein." | "Originaux   {0}    ·    Copies réencodées   {1}\nLes copies correspondent à la version réencodée enregistrée dans Photo Cold Storage." | "Originali   {0}    ·    Copie ricodificate   {1}\nLe copie coincidono con la versione ricodificata salvata in Photo Cold Storage." | "Originales   {0}    ·    Copias recodificadas   {1}\nLas copias coinciden con la versión recodificada guardada en Photo Cold Storage.";
    AUDIT_DATES: "The original content matches" | "Der Originalinhalt stimmt überein" | "Le contenu original correspond" | "Il contenuto originale coincide" | "El contenido original coincide";
    AUDIT_DATES_TEXT: "Only the modification dates of the files listed differ." | "Nur die Änderungsdaten der aufgeführten Dateien weichen ab." | "Seules les dates de modification des fichiers indiqués diffèrent." | "Differiscono solo le date di modifica dei file indicati." | "Solo difieren las fechas de modificación de los archivos indicados.";
    AUDIT_SOME: "Originals identified   {0} of {1}" | "Erkannte Originale   {0} von {1}" | "Originaux identifiés   {0} sur {1}" | "Originali identificati   {0} di {1}" | "Originales identificados   {0} de {1}";
    AUDIT_SOME_TEXT: "Each difference is listed below. Re-encoded copies are identified separately." | "Alle Unterschiede sind unten aufgeführt. Neu kodierte Kopien werden gesondert ausgewiesen." | "Chaque différence est indiquée ci-dessous. Les copies réencodées sont identifiées séparément." | "Ogni differenza è indicata di seguito. Le copie ricodificate sono identificate a parte." | "Cada diferencia se indica a continuación. Las copias recodificadas se identifican por separado.";
    AUDIT_NOTE: "Only the paths in the index are compared. To check the stored data use “Verify integrity”." | "Verglichen werden nur die Pfade des Index. Um die gespeicherten Daten zu prüfen, nutze „Integrität prüfen“." | "Seuls les chemins de l’index sont comparés. Pour contrôler les données enregistrées, utilisez « Vérifier l’intégrité »." | "Vengono confrontati solo i percorsi dell’indice. Per controllare i dati salvati usa «Verifica integrità»." | "Se comparan solo las rutas del índice. Para comprobar los datos almacenados usa «Verificar integridad».";
    AUDIT_REVIEW: "Review in the collection" | "In der Sammlung ansehen" | "Voir dans la collection" | "Controlla nella raccolta" | "Revisar en la colección";
    AUDIT_STATUS_SAME: "The folder matches the index" | "Der Ordner stimmt mit dem Index überein" | "Le dossier correspond à l’index" | "La cartella coincide con l’indice" | "La carpeta coincide con el índice";
    AUDIT_STATUS: "Comparison finished   ·   {0}" | "Vergleich beendet   ·   {0}" | "Comparaison terminée   ·   {0}" | "Confronto terminato   ·   {0}" | "Comparación terminada   ·   {0}";
    B_MISSING: "Missing" | "Fehlend" | "Absents" | "Mancanti" | "Ausentes";
    B_CHANGED: "Different content" | "Anderer Inhalt" | "Contenu différent" | "Contenuto diverso" | "Contenido distinto";
    B_COPY: "Re-encoded copies" | "Neu kodierte Kopien" | "Copies réencodées" | "Copie ricodificate" | "Copias recodificadas";
    B_DATE: "Different date" | "Anderes Datum" | "Autre date" | "Altra data" | "Otra fecha";
    B_UNREADABLE: "Not readable" | "Nicht lesbar" | "Illisibles" | "Non letti" | "Sin leer";
    L_DATE: "Same content, different date" | "Gleicher Inhalt, anderes Datum" | "Même contenu, date différente" | "Stesso contenuto, data diversa" | "Mismo contenido, fecha distinta";
    L_COPY: "Re-encoded copy" | "Neu kodierte Kopie" | "Copie réencodée" | "Copia ricodificata" | "Copia recodificada";
    L_CHANGED: "Different content" | "Anderer Inhalt" | "Contenu différent" | "Contenuto diverso" | "Contenido distinto";
    L_MISSING: "Not found" | "Nicht gefunden" | "Introuvable" | "Non trovato" | "No se encuentra";
    L_UNREADABLE: "Could not be read" | "Konnte nicht gelesen werden" | "Lecture impossible" | "Impossibile leggere" | "No se pudo leer";

    // Visor
    LOADING: "Loading preview…" | "Vorschau wird geladen…" | "Chargement de l’aperçu…" | "Caricamento dell’anteprima…" | "Cargando vista previa…";
    NO_PREVIEW: "Preview not available" | "Keine Vorschau verfügbar" | "Aperçu non disponible" | "Anteprima non disponibile" | "Vista previa no disponible";
    PREVIOUS: "Previous" | "Zurück" | "Précédente" | "Precedente" | "Anterior";
    NEXT: "Next" | "Weiter" | "Suivante" | "Successiva" | "Siguiente";
    COMPARE_RECODED: "Compare with re-encoded JPG" | "Mit neu kodiertem JPG vergleichen" | "Comparer avec le JPG réencodé" | "Confronta con il JPG ricodificato" | "Comparar con JPG recodificado";
    THUMB_NOTE: "Thumbnail from the archive · The full photo is rebuilt on demand." | "Miniaturbild aus dem Archiv · Das ganze Foto wird bei Bedarf wiederhergestellt." | "Miniature de l’archive · La photo complète est reconstruite à la demande." | "Miniatura dell’archivio · La foto completa viene ricostruita su richiesta." | "Miniatura del archivo · La foto completa se reconstruye bajo demanda.";
    VIEW_FULL: "View full photo" | "Ganzes Foto ansehen" | "Voir la photo complète" | "Vedi foto completa" | "Ver foto completa";
    EXTRACT_THIS: "Extract this file…" | "Diese Datei entpacken…" | "Extraire ce fichier…" | "Estrai questo file…" | "Extraer este archivo…";
    TOO_BIG: "This photo is over the viewer’s limit. You can extract it to a folder." | "Dieses Foto überschreitet die Grenze der Ansicht. Du kannst es in einen Ordner entpacken." | "Cette photo dépasse la limite de la visionneuse. Vous pouvez l’extraire dans un dossier." | "Questa foto supera il limite del visualizzatore. Puoi estrarla in una cartella." | "Esta foto supera el límite del visor. Puedes extraerla en una carpeta.";
    FULL_TITLE: "Rebuilding the photo" | "Foto wird wiederhergestellt" | "Reconstruction de la photo" | "Ricostruzione della foto" | "Reconstruyendo la foto";
    FULL_STEP: "Reading the data it needs and checking its fingerprint…" | "Nötige Daten werden gelesen und die Prüfsumme kontrolliert…" | "Lecture des données nécessaires et contrôle de l’empreinte…" | "Lettura dei dati necessari e controllo dell’impronta…" | "Leyendo los datos necesarios y comprobando la huella…";
    FULL_GROUP: "The photo depends on others in its group. Only the selected one will be shown." | "Das Foto hängt von anderen der Gruppe ab. Angezeigt wird nur die Auswahl." | "La photo dépend d’autres du groupe. Seule la sélection sera affichée." | "La foto dipende da altre del gruppo. Verrà mostrata solo quella selezionata." | "La foto depende de otras del grupo. Solo se mostrará la selección.";
    FULL_ONE: "Checking the photo…" | "Foto wird geprüft…" | "Contrôle de la photo…" | "Controllo della foto…" | "Comprobando la foto…";
    FULL_OPEN: "Opening the picture…" | "Bild wird geöffnet…" | "Ouverture de l’image…" | "Apertura dell’immagine…" | "Abriendo la imagen…";
    FULL_BAD: "The photo could not be displayed. You can extract the original file." | "Das Foto konnte nicht angezeigt werden. Du kannst die Originaldatei entpacken." | "La photo n’a pas pu être affichée. Vous pouvez extraire le fichier d’origine." | "Impossibile mostrare la foto. Puoi estrarre il file originale." | "No se pudo mostrar la foto. Puedes extraer el archivo original.";
    FULL_PART: "The photo was not received in full." | "Das Foto wurde nicht vollständig empfangen." | "La photo n’a pas été reçue en entier." | "La foto non è stata ricevuta per intero." | "La foto no se ha recibido completa.";
    FROM_ARCHIVE: "Photo from the archive" | "Foto aus dem Archiv" | "Photo de l’archive" | "Foto dell’archivio" | "Foto del archivo";
    VIEW_HINT: "Scroll to zoom and drag to move." | "Mausrad zum Zoomen, Ziehen zum Verschieben." | "Molette pour zoomer, glissez pour vous déplacer." | "Rotella per ingrandire, trascina per spostarti." | "Rueda para ampliar y arrastra para desplazarte.";
    FIT: "Fit" | "Anpassen" | "Ajuster" | "Adatta" | "Ajustar";
    BACK_TO_VIEWER: "Back to viewer" | "Zurück zur Ansicht" | "Retour à l’aperçu" | "Torna al visualizzatore" | "Volver al visor";
    EXTRACT_PHOTO: "Extract photo…" | "Foto entpacken…" | "Extraire la photo…" | "Estrai foto…" | "Extraer foto…";

    // Comparador
    CMP_TITLE: "Preparing comparison" | "Vergleich wird vorbereitet" | "Préparation de la comparaison" | "Preparazione del confronto" | "Preparando comparación";
    CMP_STEP: "Re-encoding in memory. No copies are written to disk." | "Neu kodieren im Speicher. Es werden keine Kopien auf die Festplatte geschrieben." | "Réencodage en mémoire. Aucune copie n’est écrite sur le disque." | "Ricodifica in memoria. Non vengono scritte copie su disco." | "Recodificando en memoria. No se escriben copias en disco.";
    CMP_OPEN: "Opening both pictures at full resolution…" | "Beide Bilder werden in voller Auflösung geöffnet…" | "Ouverture des deux images en pleine résolution…" | "Apertura di entrambe le immagini a piena risoluzione…" | "Abriendo ambas imágenes a resolución completa…";
    CMP_KEEP: "The original will be kept" | "Das Original bleibt erhalten" | "L’original sera conservé" | "Verrà mantenuto l’originale" | "Se conservará el original";
    CMP_KEEP_TEXT: "{0} is already smaller, already uses that quantisation or cannot be re-encoded compatibly. Photo Cold Storage will store it unchanged." | "{0} ist bereits kleiner, nutzt diese Quantisierung schon oder lässt sich nicht kompatibel neu kodieren. Photo Cold Storage speichert es unverändert." | "{0} est déjà plus petit, utilise déjà cette quantification ou ne peut pas être réencodé de façon compatible. Photo Cold Storage l’enregistrera sans le modifier." | "{0} occupa già meno spazio, usa già quella quantizzazione o non può essere ricodificato in modo compatibile. Photo Cold Storage lo salverà senza modifiche." | "{0} ya ocupa menos, ya tiene esa cuantización o no admite recodificación compatible. Photo Cold Storage lo guardará sin alterarlo.";
    CMP_BAD: "This photo could not be displayed." | "Dieses Foto konnte nicht angezeigt werden." | "Cette photo n’a pas pu être affichée." | "Impossibile mostrare questa foto." | "No se pudo mostrar esta fotografía.";
    CMP_SIZES: "The pictures no longer have the same size. Add the photo again." | "Die Bilder sind nicht mehr gleich groß. Füge das Foto erneut hinzu." | "Les images n’ont plus la même taille. Ajoutez de nouveau la photo." | "Le immagini non hanno più le stesse dimensioni. Aggiungi di nuovo la foto." | "Las imágenes ya no coinciden en tamaño. Vuelve a añadir la foto.";
    ORIGINAL: "Original" | "Original" | "Original" | "Originale" | "Original";
    CMP_HINT: "Drag the line to compare. Scroll to zoom and drag the photo to move it." | "Ziehe die Linie zum Vergleichen. Mausrad zum Zoomen, Foto ziehen zum Verschieben." | "Glissez la ligne pour comparer. Molette pour zoomer, glissez la photo pour la déplacer." | "Trascina la linea per confrontare. Usa la rotella per ingrandire e trascina la foto per spostarla." | "Arrastra la línea para comparar. Usa la rueda para ampliar y arrastra la foto para moverla.";
    CENTER_LINE: "Centre divider" | "Linie zentrieren" | "Centrer la ligne" | "Centra divisore" | "Centrar divisor";
    CHANGES: "Changes ×8" | "Änderungen ×8" | "Écarts ×8" | "Differenze ×8" | "Cambios ×8";
    CHANGES_TIP: "Shows the absolute difference of each colour channel multiplied by eight. Black means identical pixels." | "Zeigt die absolute Abweichung jedes Farbkanals, achtfach verstärkt. Schwarz bedeutet identische Pixel." | "Montre l’écart absolu de chaque canal de couleur multiplié par huit. Le noir indique des pixels identiques." | "Mostra la differenza assoluta di ogni canale di colore moltiplicata per otto. Il nero indica pixel identici." | "Muestra la diferencia absoluta de cada canal de color multiplicada por ocho. El negro indica píxeles iguales.";
    COMPUTING: "Computing…" | "Wird berechnet…" | "Calcul…" | "Calcolo…" | "Calculando…";
    BACK_TO_LINE: "Back to divider" | "Zurück zur Linie" | "Retour à la ligne" | "Torna al divisore" | "Volver al divisor";
    BACK_TO_LINE_TIP: "Go back to the same spot of the photo with the divider." | "Zur selben Stelle des Fotos mit der Trennlinie zurückkehren." | "Revenir au même endroit de la photo avec la ligne." | "Torna allo stesso punto della foto con il divisore." | "Volver al mismo punto de la foto con el divisor.";
    DIFF_NONE: "The RGB pixels are identical." | "Die RGB-Pixel sind identisch." | "Les pixels RVB sont identiques." | "I pixel RGB sono identici." | "Los píxeles RGB son idénticos.";
    DIFF_TEXT: "Difference ×8    ·    Black = no change    ·    Mean error {0}/255    ·    PSNR {1} dB" | "Abweichung ×8    ·    Schwarz = keine Änderung    ·    Mittlerer Fehler {0}/255    ·    PSNR {1} dB" | "Écart ×8    ·    Noir = aucun changement    ·    Erreur moyenne {0}/255    ·    PSNR {1} dB" | "Differenza ×8    ·    Nero = nessun cambiamento    ·    Errore medio {0}/255    ·    PSNR {1} dB" | "Diferencia ×8    ·    Negro = sin cambios    ·    Error medio {0}/255    ·    PSNR {1} dB";

    // Motor
    ENGINE_START: "The compression engine could not be started. {0}" | "Das Komprimierungsmodul konnte nicht gestartet werden. {0}" | "Le moteur de compression n’a pas pu démarrer. {0}" | "Impossibile avviare il motore di compressione. {0}" | "No se pudo iniciar el motor. {0}";
    ENGINE_STOPPED: "The compression engine stopped. {0}" | "Das Komprimierungsmodul wurde beendet. {0}" | "Le moteur de compression s’est arrêté. {0}" | "Il motore di compressione si è fermato. {0}" | "El motor se detuvo. {0}";
    ENGINE_NO_RESULT: "The compression engine did not confirm the result." | "Das Komprimierungsmodul hat das Ergebnis nicht bestätigt." | "Le moteur de compression n’a pas confirmé le résultat." | "Il motore di compressione non ha confermato il risultato." | "El motor no confirmó el resultado.";
    ENGINE_NO_CHECK: "The compression engine did not confirm the block check." | "Das Komprimierungsmodul hat die Prüfung der Blöcke nicht bestätigt." | "Le moteur de compression n’a pas confirmé le contrôle des blocs." | "Il motore di compressione non ha confermato il controllo dei blocchi." | "El motor no confirmó la comprobación de los bloques.";
    BAD_INDEX: "The index of the archive could not be read." | "Der Index des Archivs konnte nicht gelesen werden." | "L’index de l’archive n’a pas pu être lu." | "Impossibile leggere l’indice dell’archivio." | "No se pudo leer el índice del archivo.";
    INDEX_CHANGED: "The index has changed. Open the archive again." | "Der Index hat sich geändert. Öffne das Archiv erneut." | "L’index a changé. Ouvrez de nouveau l’archive." | "L’indice è cambiato. Riapri l’archivio." | "El índice ha cambiado. Vuelve a abrir el archivo.";
    AUDIT_PART: "The comparison is incomplete. Open the archive again." | "Der Vergleich ist unvollständig. Öffne das Archiv erneut." | "La comparaison est incomplète. Ouvrez de nouveau l’archive." | "Il confronto è incompleto. Riapri l’archivio." | "La comparación está incompleta. Vuelve a abrir el archivo.";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completos_y_con_los_mismos_huecos() {
        let holes = |s: &str| (0..10).map(|n| s.matches(&format!("{{{n}}}")).count()).collect::<Vec<_>>();
        for (name, t) in super::CATALOG {
            for (s, lang) in t.0.iter().zip(LANGS) {
                assert!(!s.trim().is_empty(), "{name} vacío en {}", lang.1);
                assert_eq!(holes(s), holes(t.0[4]), "{name} en {}", lang.1);
                assert_eq!(s.trim_end().ends_with('…'), t.0[4].trim_end().ends_with('…'), "{name} en {}", lang.1);
                assert!(!s.contains('\''), "{name} usa un apóstrofo recto en {}", lang.1);
            }
        }
    }

    #[test]
    fn idiomas() {
        assert_eq!(parse("es-ES"), Some(Lang::Es));
        assert_eq!(parse("fr_CA.UTF-8"), Some(Lang::Fr));
        assert_eq!(parse("pt-BR"), None);
        assert_eq!(fill("{0} de {1} {x}", &["a", "{0}"]), "a de {0} {x}");
    }
}
