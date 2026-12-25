//! UI translation: English is the key; German and Romanian are complete.
//! French, Spanish, Italian, Portuguese, Dutch and Polish cover core UI labels.

use crate::config::Language;
use std::{
    collections::HashMap,
    fmt::Display,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
enum Lang {
    En = 0,
    De = 1,
    Ro = 2,
    Fr = 3,
    Es = 4,
    It = 5,
    Pt = 6,
    Nl = 7,
    Pl = 8,
}

const LANG_UNSET: u8 = 255;
static ACTIVE_LANG: AtomicU8 = AtomicU8::new(LANG_UNSET);

impl Lang {
    fn from_u8(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::En),
            1 => Some(Self::De),
            2 => Some(Self::Ro),
            3 => Some(Self::Fr),
            4 => Some(Self::Es),
            5 => Some(Self::It),
            6 => Some(Self::Pt),
            7 => Some(Self::Nl),
            8 => Some(Self::Pl),
            _ => None,
        }
    }

    fn from_locale(locale: &str) -> Self {
        let primary = locale.split(':').next().unwrap_or("");
        let code = primary.split(['_', '-', '.', '@']).next().unwrap_or("");
        if code.eq_ignore_ascii_case("de") {
            Self::De
        } else if code.eq_ignore_ascii_case("ro") {
            Self::Ro
        } else if code.eq_ignore_ascii_case("fr") {
            Self::Fr
        } else if code.eq_ignore_ascii_case("es") {
            Self::Es
        } else if code.eq_ignore_ascii_case("it") {
            Self::It
        } else if code.eq_ignore_ascii_case("pt") {
            Self::Pt
        } else if code.eq_ignore_ascii_case("nl") {
            Self::Nl
        } else if code.eq_ignore_ascii_case("pl") {
            Self::Pl
        } else {
            Self::En
        }
    }
}

/// Safely read `$XDG_CONFIG_HOME/ricebowl/ui-language.json` (rejects symlinks & oversized files).
pub fn read_ricebowl_ui_language() -> Option<String> {
    use std::path::PathBuf;
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    let path = base.join("ricebowl").join("ui-language.json");
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() || meta.len() > 1024 {
        return None;
    }
    let text = std::fs::read_to_string(&path).ok()?;
    if !text.contains("\"version\": 1") && !text.contains("\"version\":1") {
        return None;
    }
    let (_, after) = text.split_once("\"language\"")?;
    let after = after.trim_start().strip_prefix(':')?.trim_start();
    let rest = after.strip_prefix('"')?;
    let (code, _) = rest.split_once('"')?;
    (code != "auto" && !code.is_empty()).then(|| code.to_owned())
}

fn resolve_with_prefs(
    setting: Language,
    var: impl Fn(&str) -> Option<String>,
    ricebowl_pref: Option<String>,
) -> Lang {
    match setting {
        Language::English => Lang::En,
        Language::German => Lang::De,
        Language::Romanian => Lang::Ro,
        Language::French => Lang::Fr,
        Language::Spanish => Lang::Es,
        Language::Italian => Lang::It,
        Language::Portuguese => Lang::Pt,
        Language::Dutch => Lang::Nl,
        Language::Polish => Lang::Pl,
        Language::Auto => {
            for key in ["LC_ALL", "LC_MESSAGES", "LANGUAGE"] {
                if let Some(val) = var(key).filter(|v| !v.is_empty()) {
                    return Lang::from_locale(&val);
                }
            }
            if let Some(pref) = ricebowl_pref.filter(|v| !v.is_empty() && v != "auto") {
                return Lang::from_locale(&pref);
            }
            if let Some(val) = var("LANG").filter(|v| !v.is_empty()) {
                return Lang::from_locale(&val);
            }
            Lang::En
        }
    }
}

/// The first non-empty of `LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, `ui-language.json`, `LANG` decides.
#[cfg(test)]
fn resolve(var: impl Fn(&str) -> Option<String>) -> Lang {
    resolve_with_prefs(Language::Auto, var, None)
}

/// Update the live UI language immediately (used on startup and in Preferences / Options).
pub fn set_language(setting: Language) {
    let resolved = resolve_with_prefs(
        setting,
        |key| std::env::var(key).ok(),
        read_ricebowl_ui_language(),
    );
    ACTIVE_LANG.store(resolved as u8, Ordering::Relaxed);
}

fn current() -> Lang {
    // Unit tests compare English texts whatever the machine's locale is.
    if cfg!(test) {
        return Lang::En;
    }
    if let Some(lang) = Lang::from_u8(ACTIVE_LANG.load(Ordering::Relaxed)) {
        return lang;
    }
    let resolved = resolve_with_prefs(
        Language::Auto,
        |key| std::env::var(key).ok(),
        read_ricebowl_ui_language(),
    );
    ACTIVE_LANG.store(resolved as u8, Ordering::Relaxed);
    resolved
}

/// Format a menu / combo label for a `Language` variant using native names + `(partly English)`.
pub fn language_menu_label(setting: Language) -> String {
    if setting == Language::Auto {
        t("Automatic").to_owned()
    } else if setting.is_partial() {
        format!("{} ({})", setting.native_label(), t("partly English"))
    } else {
        setting.native_label().to_owned()
    }
}

fn lookup_map(
    cell: &'static OnceLock<HashMap<&'static str, &'static str>>,
    table: &'static [(&'static str, &'static str)],
    source: &'static str,
) -> &'static str {
    cell.get_or_init(|| table.iter().copied().collect())
        .get(source)
        .copied()
        .unwrap_or(source)
}

fn lookup(lang: Lang, source: &'static str) -> &'static str {
    static DE_INDEX: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static RO_INDEX: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static FR_INDEX: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static ES_INDEX: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static IT_INDEX: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static PT_INDEX: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static NL_INDEX: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static PL_INDEX: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();

    match lang {
        Lang::En => source,
        Lang::De => lookup_map(&DE_INDEX, GERMAN, source),
        Lang::Ro => lookup_map(&RO_INDEX, crate::i18n_ro::ROMANIAN, source),
        Lang::Fr => lookup_map(&FR_INDEX, crate::i18n_eu::FRENCH, source),
        Lang::Es => lookup_map(&ES_INDEX, crate::i18n_eu::SPANISH, source),
        Lang::It => lookup_map(&IT_INDEX, crate::i18n_eu::ITALIAN, source),
        Lang::Pt => lookup_map(&PT_INDEX, crate::i18n_eu::PORTUGUESE, source),
        Lang::Nl => lookup_map(&NL_INDEX, crate::i18n_eu::DUTCH, source),
        Lang::Pl => lookup_map(&PL_INDEX, crate::i18n_eu::POLISH, source),
    }
}

/// Replace each `{}` of the template with the next argument.
fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut parts = template.split("{}");
    let mut text = parts.next().unwrap_or_default().to_owned();
    let mut args = args.iter();
    for part in parts {
        if let Some(arg) = args.next() {
            text.push_str(&arg.to_string());
        }
        text.push_str(part);
    }
    text
}

/// Translate a UI text; unknown texts stay English.
pub fn t(source: &'static str) -> &'static str {
    lookup(current(), source)
}

/// Translate a text with `{}` placeholders and fill them in order.
pub fn tf(template: &'static str, args: &[&dyn Display]) -> String {
    fill(t(template), args)
}

#[rustfmt::skip]
static GERMAN: &[(&str, &str)] = &[
    ("Terminate (SIGTERM)", "Beenden (SIGTERM)"),
    ("Language", "Sprache"),
    ("partly English", "teilweise Englisch"),
    ("Force kill (SIGKILL)", "Beenden erzwingen (SIGKILL)"),
    ("Pause (SIGSTOP)", "Anhalten (SIGSTOP)"),
    ("Resume (SIGCONT)", "Fortsetzen (SIGCONT)"),
    ("Taskotto refuses to signal PID 1 or itself", "Taskotto sendet keine Signale an PID 1 oder sich selbst"),
    ("Process exited or its PID was reused; refresh the list", "Prozess beendet oder PID neu vergeben; Liste aktualisieren"),
    ("Memory", "Arbeitsspeicher"),
    ("I/O rate", "E/A-Rate"),
    ("Name", "Name"),
    ("Unknown", "Unbekannt"),
    ("Memory used", "Speicher belegt"),
    ("Memory total", "Speicher gesamt"),
    ("Processes", "Prozesse"),
    ("Uptime", "Betriebszeit"),
    ("Receive", "Empfangen"),
    ("Send", "Senden"),
    ("Disk read", "Lesen"),
    ("Disk write", "Schreiben"),
    ("Process", "Prozess"),
    ("Threads", "Threads"),
    ("Saved startup RicePack unavailable (using normal theme selection): {}: {}. Repair or clear it in Preferences → RicePack library", "Gespeichertes Start-RicePack nicht verfügbar (normale Designwahl): {}: {}. In Einstellungen → RicePack-Bibliothek reparieren oder entfernen"),
    ("Selected PID identity changed before cgroup inspection", "Der gewählte Prozess (PID) hat sich vor der cgroup-Prüfung geändert"),
    ("cgroup v2 hierarchy unavailable or not mounted here", "cgroup-v2-Hierarchie nicht verfügbar oder hier nicht eingehängt"),
    ("Cannot read cgroup membership: {}", "cgroup-Zugehörigkeit nicht lesbar: {}"),
    ("No valid unified cgroup v2 membership", "Keine gültige cgroup-v2-Zugehörigkeit"),
    ("Invalid cgroup path", "Ungültiger cgroup-Pfad"),
    ("Cgroup unavailable: {}", "cgroup nicht verfügbar: {}"),
    ("Cgroup path escapes mounted hierarchy", "cgroup-Pfad verlässt die eingehängte Hierarchie"),
    ("Cannot identify cgroup inode: {}", "cgroup-Inode nicht bestimmbar: {}"),
    ("Selected PID identity changed during cgroup inspection", "Der gewählte Prozess (PID) hat sich während der cgroup-Prüfung geändert"),
    ("Cannot recheck cgroup membership: {}", "cgroup-Zugehörigkeit nicht erneut prüfbar: {}"),
    ("Selected process moved to another cgroup during inspection", "Der Prozess wurde während der Prüfung in eine andere cgroup verschoben"),
    ("Cgroup changed during inspection: {}", "cgroup während der Prüfung geändert: {}"),
    ("Cgroup was replaced during inspection", "cgroup wurde während der Prüfung ersetzt"),
    ("Docker-like cgroup scope", "Docker-artiger cgroup-Scope"),
    ("ID prefix {} (unverified)", "ID-Präfix {} (ungeprüft)"),
    ("Podman-like cgroup scope", "Podman-artiger cgroup-Scope"),
    ("Flatpak-like cgroup scope", "Flatpak-artiger cgroup-Scope"),
    ("systemd service-like path segment", "systemd-Service-artiges Pfadsegment"),
    ("systemd scope-like path segment", "systemd-Scope-artiges Pfadsegment"),
    ("Selected process identity is absent from the sampled tree", "Der gewählte Prozess fehlt im erfassten Baum"),
    ("Tree is larger than the {}-process inspection limit", "Der Baum überschreitet die Prüfgrenze von {} Prozessen"),
    ("PID identity changed", "PID wurde neu vergeben"),
    ("Enter a command first", "Zuerst einen Befehl eingeben"),
    ("RicePack reload failed (keeping the last valid design): {}", "RicePack konnte nicht neu geladen werden (letztes gültiges Design bleibt): {}"),
    ("Reloaded RicePack: {}", "RicePack neu geladen: {}"),
    ("Cannot scan RicePack library: {}", "RicePack-Bibliothek nicht lesbar: {}"),
    ("Cannot preview RicePack: {}", "Keine Vorschau des RicePacks möglich: {}"),
    ("Previewing {} — choose Revert or Keep for session", "Vorschau von {} — „Verwerfen“ oder „Für Sitzung behalten“ wählen"),
    ("RicePack preview reverted; previous appearance restored", "Vorschau verworfen; vorheriges Aussehen wiederhergestellt"),
    ("RicePack active for this session; saved design unchanged", "RicePack für diese Sitzung aktiv; gespeichertes Design unverändert"),
    ("RicePack library", "RicePack-Bibliothek"),
    ("Local designs: {}", "Lokale Designs: {}"),
    ("Refresh library", "Bibliothek neu laden"),
    ("{} designs", "{} Designs"),
    ("Choose a local RicePack…", "Lokales RicePack wählen…"),
    ("⚠ {} (invalid)", "⚠ {} (ungültig)"),
    ("Pack file", "Pack-Datei"),
    ("Use this RicePack at startup", "Dieses RicePack beim Start nutzen"),
    ("Startup RicePack must be an absolute .toml file path", "Start-RicePack muss ein absoluter Pfad zu einer .toml-Datei sein"),
    ("Cannot pin RicePack: {}", "RicePack nicht festlegbar: {}"),
    ("Clear startup RicePack", "Start-RicePack entfernen"),
    ("Startup design: {}", "Start-Design: {}"),
    ("Opt-in only. A missing or broken saved design falls back to normal Taskotto on next start. CLI and RiceBowl RicePack paths take precedence.", "Nur auf Wunsch. Fehlt das Design oder ist es defekt, startet Taskotto normal. RicePack-Pfade von CLI und RiceBowl haben Vorrang."),
    ("Preview design", "Design ansehen"),
    ("Import to library", "In Bibliothek importieren"),
    ("Imported design: {}", "Design importiert: {}"),
    ("RicePack import failed: {}", "RicePack-Import fehlgeschlagen: {}"),
    ("Preview: {} · changes are temporary", "Vorschau: {} · Änderungen sind vorübergehend"),
    ("Keep for session", "Für Sitzung behalten"),
    ("Revert preview", "Vorschau verwerfen"),
    ("Export to", "Exportieren nach"),
    ("Export current appearance", "Aktuelles Aussehen exportieren"),
    ("Exported design: {}", "Design exportiert: {}"),
    ("RicePack export failed: {}", "RicePack-Export fehlgeschlagen: {}"),
    ("Preview changes only this window. Import and export never overwrite files. RicePacks cannot run commands or change monitoring permissions.", "Die Vorschau ändert nur dieses Fenster. Import und Export überschreiben keine Dateien. RicePacks können keine Befehle ausführen und keine Überwachungsrechte ändern."),
    ("Monitoring error: {}", "Überwachungsfehler: {}"),
    ("PSS inspection worker exited unexpectedly", "PSS-Prüfung unerwartet abgebrochen"),
    ("Cgroup inspection worker exited unexpectedly", "cgroup-Prüfung unerwartet abgebrochen"),
    ("Could not save preferences: {}", "Einstellungen nicht gespeichert: {}"),
    ("Wait for the first process sample to freeze order", "Zum Fixieren erst auf die erste Messung warten"),
    ("Reading /proc…", "/proc wird gelesen…"),
    ("↻ Refresh", "↻ Aktualisieren"),
    ("Refresh now (F5)", "Jetzt aktualisieren (F5)"),
    ("Applications", "Anwendungen"),
    ("Performance", "Leistung"),
    ("Network", "Netzwerk"),
    ("Users", "Benutzer"),
    ("Details", "Details"),
    ("Preferences", "Einstellungen"),
    ("WORKSPACE", "BEREICHE"),
    ("⚙  Preferences", "⚙  Einstellungen"),
    ("{} running", "{} aktiv"),
    ("Search name, command, PID, user…", "Name, Befehl, PID, Benutzer suchen…"),
    ("Sort: {}", "Sortierung: {}"),
    ("DESC", "AB"),
    ("ASC", "AUF"),
    ("Reverse sort", "Sortierung umkehren"),
    ("Freeze order", "Reihenfolge fixieren"),
    ("Keep the current visible order as CPU and memory values change; Ctrl+Shift+Space", "Aktuelle Reihenfolge beibehalten, auch wenn sich CPU und Speicher ändern; Strg+Umschalt+Leertaste"),
    ("Tree", "Baum"),
    ("Loading process information…", "Prozessdaten werden geladen…"),
    ("No matching processes", "Keine passenden Prozesse"),
    ("Try another search or change the filters in Preferences.", "Andere Suche versuchen oder Filter in den Einstellungen ändern."),
    ("Clear search", "Suche löschen"),
    ("PROCESS", "PROZESS"),
    ("MEMORY", "SPEICHER"),
    ("I/O RATE", "E/A-RATE"),
    ("USER", "BENUTZER"),
    ("Unavailable", "Nicht verfügbar"),
    ("{} shown", "{} angezeigt"),
    ("Terminate…", "Beenden…"),
    ("Select a process to inspect or manage it", "Prozess zum Prüfen oder Verwalten wählen"),
    ("Live system activity · last 120 samples", "Aktuelle Systemaktivität · letzte 120 Messungen"),
    ("CPU  {}%", "CPU  {}%"),
    ("{} logical CPUs · Uptime {}", "{} logische CPUs · Betriebszeit {}"),
    ("Memory  {}%", "Arbeitsspeicher  {}%"),
    ("{} used / {} total", "{} belegt / {} gesamt"),
    ("Swap: {} / {}", "Swap: {} / {}"),
    ("CPU cores", "CPU-Kerne"),
    ("CPU {} · {}%", "CPU {} · {}%"),
    ("I/O throughput", "E/A-Durchsatz"),
    ("Network (all interfaces except loopback)", "Netzwerk (alle Schnittstellen außer Loopback)"),
    ("Rx  {}", "Empf.  {}"),
    ("Tx  {}", "Ges.  {}"),
    ("Rx Accent  ·  Tx Green  ·  scale {}", "Empfang Akzent  ·  Senden Grün  ·  Skala {}"),
    ("Block devices", "Blockgeräte"),
    ("Read  {}", "Lesen  {}"),
    ("Write  {}", "Schreiben  {}"),
    ("Read accent  ·  Write green  ·  scale {}", "Lesen Akzent  ·  Schreiben Grün  ·  Skala {}"),
    ("The first sample has no rate baseline. Network totals can include virtual interfaces; disk data represents block-layer traffic, not filesystem-only I/O.", "Die erste Messung hat noch keine Raten. Netzwerksummen können virtuelle Schnittstellen enthalten; Datenträgerwerte sind Verkehr der Blockschicht, nicht nur Dateisystem-E/A."),
    ("Process details", "Prozessdetails"),
    ("Select a process from the Processes page to view its details.", "Auf der Seite Prozesse einen Prozess wählen, um Details zu sehen."),
    ("Go to Processes", "Zu den Prozessen"),
    ("Parent PID", "Eltern-PID"),
    ("User", "Benutzer"),
    ("State", "Zustand"),
    ("Nice (leader)", "Nice (Hauptthread)"),
    ("CPUs allowed (leader)", "Erlaubte CPUs (Hauptthread)"),
    ("Started (local)", "Gestartet (Ortszeit)"),
    ("Runtime", "Laufzeit"),
    ("Resident memory", "Physischer Speicher"),
    ("Virtual memory", "Virtueller Speicher"),
    ("Disk read (cumulative)", "Gelesen (gesamt)"),
    ("Disk read / second", "Gelesen pro Sekunde"),
    ("Disk written (cumulative)", "Geschrieben (gesamt)"),
    ("Disk written / second", "Geschrieben pro Sekunde"),
    ("OBSERVED PROCESS TREE", "ERFASSTER PROZESSBAUM"),
    ("{} observed processes · combined CPU {}% · sum of RSS {}", "{} erfasste Prozesse · CPU gesamt {}% · RSS-Summe {}"),
    ("Includes the selected PID and visible descendants only. RSS may count shared pages more than once; this is not unique physical memory.", "Umfasst nur die gewählte PID und sichtbare Nachkommen. RSS kann geteilte Seiten mehrfach zählen; es ist kein exklusiv belegter Speicher."),
    ("PROCESS ACTIONS", "PROZESSAKTIONEN"),
    ("Signals are sent as your current user. Root-owned processes may reject them.", "Signale werden mit deinem Benutzerkonto gesendet. Prozesse von root können sie ablehnen."),
    ("Taskotto Properties", "Taskotto-Eigenschaften"),
    ("Taskotto Settings", "Taskotto-Einstellungen"),
    ("Taskotto Options", "Taskotto-Optionen"),
    ("Taskotto Preferences", "Taskotto-Einstellungen"),
    ("Taskotto appearance and monitoring controls · no background service", "Aussehen und Überwachung von Taskotto · kein Hintergrunddienst"),
    ("RicePack active: {} · appearance overrides are session-only; other settings can still be saved", "RicePack aktiv: {} · Änderungen am Aussehen gelten nur für diese Sitzung; andere Einstellungen bleiben speicherbar"),
    ("Watching {} for changes (about every 2 seconds)", "{} wird auf Änderungen überwacht (etwa alle 2 Sekunden)"),
    ("Appearance", "Darstellung"),
    ("Rice profile", "Rice-Profil"),
    ("Density", "Dichte"),
    ("Compact", "Kompakt"),
    ("Comfortable", "Luftig"),
    ("Navigation", "Navigation"),
    ("Automatic", "Automatisch"),
    ("Sidebar", "Seitenleiste"),
    ("Top tabs", "Tabs oben"),
    ("Automatic per profile", "Automatisch je Profil"),
    ("Font scale", "Schriftgröße"),
    ("Widget spacing", "Abstände"),
    ("Chart size", "Diagrammgröße"),
    ("Corner radius", "Eckenradius"),
    ("Use profile's default corners", "Standard-Ecken des Profils"),
    ("Accent color (optional #RRGGBB)", "Akzentfarbe (optional #RRGGBB)"),
    ("Accent must be a #RRGGBB color, e.g. #4D8CFF", "Akzentfarbe muss #RRGGBB sein, z. B. #4D8CFF"),
    ("Surface color (optional #RRGGBB)", "Flächenfarbe (optional #RRGGBB)"),
    ("Text color (optional #RRGGBB)", "Textfarbe (optional #RRGGBB)"),
    ("{} must be a #RRGGBB color", "{} muss eine #RRGGBB-Farbe sein"),
    ("Low-contrast text colors automatically fall back to a readable color.", "Kontrastarme Textfarben werden durch eine lesbare Farbe ersetzt."),
    ("Component colors", "Elementfarben"),
    ("Optional overrides for controls, borders, tables and selection. Reset each color to keep the rice's original design.", "Optionale Farben für Bedienelemente, Rahmen, Tabellen und Auswahl. Zurücksetzen stellt das Rice-Design wieder her."),
    ("Controls", "Bedienelemente"),
    ("Hover", "Maus darüber"),
    ("Borders", "Rahmen"),
    ("Table background", "Tabellengrund"),
    ("Selection", "Auswahl"),
    ("Process table", "Prozesstabelle"),
    ("Freeze process order (this session)", "Reihenfolge fixieren (diese Sitzung)"),
    ("Ctrl+Shift+Space. Newly observed processes appear at the end; restarting resets the order.", "Strg+Umschalt+Leertaste. Neue Prozesse erscheinen am Ende; ein Neustart setzt die Reihenfolge zurück."),
    ("Show I/O rate (wide windows)", "E/A-Rate zeigen (breite Fenster)"),
    ("Show user (wide windows)", "Benutzer zeigen (breite Fenster)"),
    ("Row height", "Zeilenhöhe"),
    ("Use default row height", "Standard-Zeilenhöhe"),
    ("Process follow · this session", "Prozess verfolgen · diese Sitzung"),
    ("Only a deliberately followed process is recorded. Its PID and start time must both match; samples are bounded to 120, and tracking stops after three missed samples. No file is written.", "Nur ein bewusst verfolgter Prozess wird aufgezeichnet. PID und Startzeit müssen passen; höchstens 120 Messwerte, nach drei verpassten endet die Aufzeichnung. Es wird keine Datei geschrieben."),
    ("Proportional memory · on demand", "Anteiliger Speicher · auf Abruf"),
    ("Linux cgroup v2 · on demand", "Linux cgroup v2 · auf Abruf"),
    ("GPU sensors · read only", "GPU-Sensoren · nur lesen"),
    ("Battery and external power · read only", "Akku und Netzteil · nur lesen"),
    ("Linux pressure stalls · PSI", "Linux-Ressourcendruck · PSI"),
    ("Session-only history · explicit export", "Sitzungsverlauf · Export nur auf Wunsch"),
    ("{} system samples visible to this Linux sampler held in RAM (maximum 120). Nothing is saved unless you explicitly export it. No PID, process name or command is included.", "{} Systemmessungen dieser Sitzung im Arbeitsspeicher (höchstens 120). Nichts wird ohne ausdrücklichen Export gespeichert. Keine PIDs, Prozessnamen oder Befehle."),
    ("New CSV or JSON file", "Neue CSV- oder JSON-Datei"),
    ("Export session history", "Sitzungsverlauf exportieren"),
    ("Exported {} session samples: {}", "{} Messwerte exportiert: {}"),
    ("Session export failed: {}", "Export fehlgeschlagen: {}"),
    ("The file is created with user-only permissions and never overwrites an existing path. Timestamps mark GUI receipt, not exact kernel read times; the interval is nominal. Containers may have restricted system visibility. Missing PSI is blank/null, not zero.", "Die Datei wird nur für dich lesbar angelegt und überschreibt nie eine vorhandene. Zeitstempel markieren den Empfang in der Oberfläche, nicht den Lesezeitpunkt im Kernel; das Intervall ist nominell. Container sehen eventuell nicht das ganze System. Fehlendes PSI bleibt leer/null, nicht 0."),
    ("Monitoring", "Überwachung"),
    ("Refresh interval (ms)", "Aktualisierungsintervall (ms)"),
    ("Low-overhead mode (fewer samples, reduced motion)", "Sparmodus (weniger Messungen, weniger Bewegung)"),
    ("Effective monitoring interval: {} ms (at least 3000 ms). Your configured interval is preserved when switching this off. All monitors and process actions remain available.", "Wirksames Messintervall: {} ms (mindestens 3000 ms). Dein eingestelltes Intervall bleibt erhalten. Alle Anzeigen und Prozessaktionen bleiben verfügbar."),
    ("Show only my processes", "Nur meine Prozesse zeigen"),
    ("Show kernel threads", "Kernel-Threads zeigen"),
    ("The UI samples only while the application is open. Longer intervals reduce idle CPU use.", "Gemessen wird nur, solange die App offen ist. Längere Intervalle schonen die CPU."),
    ("Reset to defaults", "Auf Standard zurücksetzen"),
    ("Configuration: {}", "Konfiguration: {}"),
    ("Pressure stalls: waiting for Linux system sample…", "Ressourcendruck: warte auf Systemmessung…"),
    ("Kernel PSI counters unavailable in /proc/pressure.", "PSI-Zähler des Kernels in /proc/pressure nicht verfügbar."),
    ("Share of elapsed time that tasks waited for a resource", "Anteil der Zeit, in der Tasks auf eine Ressource warten mussten"),
    ("CPU · some stalled", "CPU · teilweise blockiert"),
    ("Memory · some stalled", "Speicher · teilweise blockiert"),
    ("Memory · full stalled", "Speicher · vollständig blockiert"),
    ("I/O · some stalled", "E/A · teilweise blockiert"),
    ("I/O · full stalled", "E/A · vollständig blockiert"),
    ("Total {}s", "Gesamt {}s"),
    ("CPU SOME · recent 10s rolling pressure samples", "CPU SOME · gleitende 10-s-Werte der letzten Messungen"),
    ("Memory stalls · SOME accent / FULL teal", "Speicherdruck · SOME Akzent / FULL Türkis"),
    ("I/O stalls · SOME accent / FULL teal", "E/A-Druck · SOME Akzent / FULL Türkis"),
    ("Pressure investigation hints · hypotheses, not diagnoses", "Hinweise zum Ressourcendruck · Vermutungen, keine Diagnosen"),
    ("Conservative display thresholds: repeated readings across 8 consecutive samples, with supporting 60s pressure. These are not kernel alert limits or proof of cause; validate with a controlled workload.", "Vorsichtige Anzeigeschwellen: wiederholte Werte über 8 aufeinanderfolgende Messungen, gestützt durch den 60-s-Druck. Keine Alarmgrenzen des Kernels und kein Ursachenbeweis; mit kontrollierter Last prüfen."),
    ("Each point is a kernel-provided rolling 10-second average at the GUI's sampling interval. Disconnected/missing measurements are not replaced with zero; trends do not prove causality.", "Jeder Punkt ist ein vom Kernel gelieferter gleitender 10-Sekunden-Mittelwert im Messintervall der Oberfläche. Fehlende Messungen werden nicht durch 0 ersetzt; Trends beweisen keine Ursache."),
    ("PSI is stalled-task time, not CPU usage, RAM usage, disk throughput or a diagnosis on its own. System-level CPU FULL is deliberately omitted; totals are cumulative since kernel start and may have different scopes in containers.", "PSI ist Wartezeit blockierter Tasks, nicht CPU- oder Speicherauslastung, Datendurchsatz oder für sich eine Diagnose. CPU FULL für das Gesamtsystem fehlt bewusst; Summen gelten seit Kernelstart und können in Containern anders abgegrenzt sein."),
    ("Power sensors: waiting for Linux system sample…", "Stromsensoren: warte auf Systemmessung…"),
    ("No power_supply battery or adapter sensors available.", "Keine Akku- oder Netzteilsensoren (power_supply) vorhanden."),
    ("External power: connected", "Netzteil: angeschlossen"),
    ("External power: disconnected", "Netzteil: nicht angeschlossen"),
    ("Battery · {}", "Akku · {}"),
    ("Status", "Status"),
    ("Charge", "Ladestand"),
    ("{}%", "{}%"),
    ("Stored energy", "Gespeicherte Energie"),
    ("{} / {} Wh", "{} / {} Wh"),
    ("{} Wh (full capacity unavailable)", "{} Wh (volle Kapazität nicht verfügbar)"),
    ("Power rate", "Leistungsaufnahme"),
    ("Linux energy fields use Wh, current capacity uses %. Charge-based sensors use different units and are never mislabeled as Wh. Missing hardware readings are not zero; no synthetic battery runtime is calculated.", "Energiewerte in Wh, Ladestand in %. Ladungsbasierte Sensoren haben andere Einheiten und werden nie als Wh ausgegeben. Fehlende Werte sind nicht 0; es wird keine Akkulaufzeit geschätzt."),
    ("GPU sensors: waiting for Linux system sample…", "GPU-Sensoren: warte auf Systemmessung…"),
    ("No DRM GPU device found in /sys/class/drm (or sysfs is unavailable).", "Kein DRM-Grafikgerät in /sys/class/drm gefunden (oder sysfs nicht verfügbar)."),
    ("driver unavailable", "Treiber unbekannt"),
    ("Unavailable (driver capability)", "Nicht verfügbar (Treiber)"),
    ("GPU busy", "GPU-Auslastung"),
    ("VRAM used / total", "VRAM belegt / gesamt"),
    ("Temperature", "Temperatur"),
    ("Power", "Leistungsaufnahme"),
    ("Core clock", "Kerntakt"),
    ("AMDGPU exposes busy/VRAM and optional hwmon values; Intel/NVIDIA utilization requires a supported driver backend. Missing fields are not zero. Some AMD APU power sensors include CPU power.", "AMDGPU liefert Auslastung/VRAM und optionale hwmon-Werte; für Intel/NVIDIA braucht es ein unterstütztes Treiber-Backend. Fehlende Werte sind nicht 0. Manche AMD-APU-Leistungswerte enthalten die CPU."),
    ("Inspect cgroup v2", "cgroup v2 prüfen"),
    ("Read selected PID's cgroup v2 resource counters once, asynchronously; no process/container control", "cgroup-v2-Zähler der gewählten PID einmalig im Hintergrund lesen; keine Prozess- oder Containersteuerung"),
    ("Last inspection was for PID {} (different from selection)", "Letzte Prüfung galt PID {} (nicht der Auswahl)"),
    ("Reading cgroup v2 counters…", "cgroup-v2-Zähler werden gelesen…"),
    ("Cgroup: {}", "cgroup: {}"),
    ("Possible service / container associations · from path names only", "Mögliche Dienst-/Container-Zuordnung · nur aus Pfadnamen"),
    ("These are unverified cgroup naming conventions, NOT confirmed systemd/Flatpak/Docker/Podman identities. No runtime API, service control or container access is used.", "Ungeprüfte Namenskonventionen, KEINE bestätigte systemd-, Flatpak-, Docker- oder Podman-Zuordnung. Keine Laufzeit-API, Dienststeuerung oder Containerzugriff."),
    ("No cgroup limit", "Kein cgroup-Limit"),
    ("CPU usage (cumulative)", "CPU-Zeit (gesamt)"),
    ("CPU throttle time", "CPU-Drosselzeit"),
    ("CPU throttle events", "CPU-Drosselungen"),
    ("Memory current", "Speicher aktuell"),
    ("Memory max", "Speicher maximal"),
    ("I/O read (cumulative)", "E/A gelesen (gesamt)"),
    ("I/O written (cumulative)", "E/A geschrieben (gesamt)"),
    ("{}% of one logical core", "{}% eines logischen Kerns"),
    ("Between two explicit inspections ({}s):", "Zwischen zwei Prüfungen ({}s):"),
    ("CPU use: {} · I/O read: {} · I/O write: {}", "CPU: {} · E/A lesen: {} · E/A schreiben: {}"),
    ("Rates unavailable: group identity changed, a counter reset or less than 0.25 s elapsed.", "Keine Raten: Gruppe gewechselt, Zähler zurückgesetzt oder weniger als 0,25 s vergangen."),
    ("Re-inspect the same selected process to compare CPU/I/O rates without continuous background polling.", "Denselben Prozess erneut prüfen, um CPU- und E/A-Raten zu vergleichen (ohne ständige Abfrage)."),
    ("Parent and immediate child cgroups · one-time snapshot", "Übergeordnete und direkte Unter-cgroups · einmalige Momentaufnahme"),
    ("{}: {}", "{}: {}"),
    ("CPU cumulative: {} · Memory current: {}", "CPU gesamt: {} · Speicher aktuell: {}"),
    ("Parent", "Übergeordnet"),
    ("No accessible parent within this mounted hierarchy.", "Keine zugängliche übergeordnete cgroup in dieser Hierarchie."),
    ("No immediate child cgroups observed.", "Keine direkten Unter-cgroups."),
    ("Child", "Unter-cgroup"),
    ("Child enumeration unavailable (permissions or hierarchy).", "Unter-cgroups nicht auflistbar (Rechte oder Hierarchie)."),
    ("Child list incomplete: inspected at most 128 entries and displayed at most 16 cgroups.", "Liste unvollständig: höchstens 128 Einträge geprüft und 16 cgroups angezeigt."),
    ("Each value is a separate, potentially nested cumulative cgroup counter. Parent and child values overlap and must never be summed. No process/container ownership is inferred from paths.", "Jeder Wert ist ein eigener, möglicherweise verschachtelter Summenzähler. Werte von über- und untergeordneten Gruppen überlappen und dürfen nicht addiert werden. Aus Pfaden wird keine Zugehörigkeit abgeleitet."),
    ("Cgroup-local stalled-task pressure · actual PSI", "Ressourcendruck dieser cgroup · echtes PSI"),
    ("Memory SOME", "Speicher SOME"),
    ("Memory FULL", "Speicher FULL"),
    ("{} · 10s {}% / 60s {}% / 300s {}% · total {}s", "{} · 10s {}% / 60s {}% / 300s {}% · gesamt {}s"),
    ("Cgroup PSI reflects task stalls in this hierarchy, NOT host-wide PSI or CPU utilization. CPU FULL is meaningful for a cgroup even though Taskotto omits system-level CPU FULL. Unsupported controllers are not reported as 0.", "cgroup-PSI zeigt Wartezeiten in dieser Hierarchie, NICHT systemweites PSI oder CPU-Auslastung. CPU FULL ist für eine cgroup sinnvoll, fehlt aber systemweit. Nicht unterstützte Controller werden nicht als 0 gemeldet."),
    ("Cgroup-local PSI unavailable (kernel, permissions or controller support).", "PSI dieser cgroup nicht verfügbar (Kernel, Rechte oder Controller)."),
    ("These are cumulative counters for this Linux cgroup, potentially including other processes and nested cgroups. They are not per-PID or container-API values; collection is a non-atomic snapshot.", "Summenzähler dieser cgroup, eventuell inklusive anderer Prozesse und Untergruppen. Keine Werte pro PID oder aus einer Container-API; die Momentaufnahme ist nicht atomar."),
    ("Measure PSS now", "PSS jetzt messen"),
    ("Read selected process and observed descendants from /proc/*/smaps_rollup on a background worker. No persistent sampling.", "Den gewählten Prozess und erfasste Nachkommen im Hintergrund aus /proc/*/smaps_rollup lesen. Keine dauerhafte Messung."),
    ("Last PSS inspection: PID {} (different from current selection)", "Letzte PSS-Messung: PID {} (nicht die aktuelle Auswahl)"),
    ("Reading proportional memory asynchronously…", "Anteiliger Speicher wird gelesen…"),
    ("Observed tree PSS: {} across {} processes", "PSS des Prozessbaums: {} über {} Prozesse"),
    ("Incomplete PSS: {} from {} of {} observed processes; missing values unavailable (not zero)", "PSS unvollständig: {} aus {} von {} erfassten Prozessen; fehlende Werte sind nicht verfügbar (nicht 0)"),
    ("PSS is each process's proportional share of its resident pages, not unique RAM owned by this tree. Memory maps may change during collection; permission restrictions and exiting PIDs can make results incomplete.", "PSS ist der anteilige Teil der residenten Seiten je Prozess, kein exklusiv belegter Speicher. Die Zuordnung kann sich während der Messung ändern; fehlende Rechte und endende Prozesse machen Ergebnisse unvollständig."),
    ("PSS unavailable: {}", "PSS nicht verfügbar: {}"),
    ("Stop following", "Verfolgung beenden"),
    ("Follow selected process", "Gewählten Prozess verfolgen"),
    ("Remember up to 120 live CPU and RSS samples for this exact Linux process", "Bis zu 120 CPU- und RSS-Werte genau dieses Prozesses merken"),
    ("Clear history", "Verlauf löschen"),
    ("Ended: 3 missed samples (no automatic PID reattach)", "Beendet: 3 Messungen verpasst (keine automatische neue PID-Zuordnung)"),
    ("Temporarily unavailable: waiting for a matching sample", "Vorübergehend nicht verfügbar: warte auf passende Messung"),
    ("Following live process", "Prozess wird verfolgt"),
    ("{} · PID {} · {}", "{} · PID {} · {}"),
    ("Show last", "Zeitraum"),
    ("30 seconds", "30 Sekunden"),
    ("2 minutes", "2 Minuten"),
    ("All samples", "Alle Werte"),
    ("Time windows are relative to the latest matching process sample; an ended process keeps its last measured history.", "Zeiträume zählen ab der letzten passenden Messung; ein beendeter Prozess behält seinen Verlauf."),
    ("Waiting for the next sample…", "Warte auf die nächste Messung…"),
    ("Timestamps unavailable for this history window.", "Für diesen Zeitraum fehlen Zeitstempel."),
    ("CPU · latest {}% · peak {}%", "CPU · zuletzt {}% · Spitze {}%"),
    ("RSS · latest {} MiB · peak {} MiB", "RSS · zuletzt {} MiB · Spitze {} MiB"),
    ("Export followed process", "Verfolgten Prozess exportieren"),
    ("Save CSV / JSON", "CSV / JSON speichern"),
    ("Exported {} followed-process samples: {}", "{} Prozess-Messwerte exportiert: {}"),
    ("Process-follow export failed: {}", "Export des Prozessverlaufs fehlgeschlagen: {}"),
    ("Explicit export includes the selected PID and start ticks, CPU and RSS but no command/name. A new owner-readable file is created; existing files are never overwritten.", "Der Export enthält PID, Startzeit, CPU und RSS, aber weder Befehl noch Namen. Es entsteht eine neue, nur für dich lesbare Datei; vorhandene werden nie überschrieben."),
    ("Confirm process action", "Prozessaktion bestätigen"),
    ("{} — PID {}", "{} — PID {}"),
    ("Action: {}", "Aktion: {}"),
    ("SIGKILL prevents the process from cleaning up or saving data.", "Mit SIGKILL kann der Prozess nicht aufräumen oder Daten speichern."),
    ("SIGTERM gives the application a chance to exit gracefully.", "SIGTERM gibt der Anwendung die Chance, sich ordentlich zu beenden."),
    ("Cancel", "Abbrechen"),
    ("Confirm action", "Bestätigen"),
    ("{} sent to PID {}", "{} an PID {} gesendet"),
    ("Action failed for PID {}: {}", "Aktion für PID {} fehlgeschlagen: {}"),
    ("Create New Task", "Neuen Task erstellen"),
    ("Type the name of a program or command to open.", "Name eines Programms oder Befehls zum Öffnen eingeben."),
    ("Open:", "Öffnen:"),
    ("Runs as your current Linux user; no administrator elevation.", "Läuft mit deinem Linux-Benutzer, ohne Administratorrechte."),
    ("Run", "Ausführen"),
    ("Could not start task: {}", "Task konnte nicht gestartet werden: {}"),
    ("Dismiss ×", "Schließen ×"),
    ("Unavailable (permissions)", "Nicht verfügbar (Rechte)"),
    ("Charging", "Lädt"),
    ("Discharging", "Entlädt"),
    ("Full", "Voll"),
    ("Not charging", "Lädt nicht"),
    ("Running", "Läuft"),
    ("Sleeping", "Schläft"),
    ("Disk sleep", "Wartet"),
    ("Stopped", "Angehalten"),
    ("Zombie", "Zombie"),
    ("Idle", "Leerlauf"),
    ("Dead", "Tot"),
    ("Other", "Sonstige"),
    ("Use preset", "Vorgabe nutzen"),
    (" Host CPU busy: {}% (separate utilization signal).", " CPU-Auslastung des Systems: {}% (eigenes Signal)."),
    ("Possible sustained CPU contention", "Möglicher dauerhafter CPU-Engpass"),
    ("CPU SOME stalls: {}% (10s), {}% (60s), >=10% in at least 6 of 8 recent readings.{}", "CPU-SOME-Wartezeit: {}% (10s), {}% (60s), >=10% in mindestens 6 der letzten 8 Messungen.{}"),
    ("Inspect the CPU process list and any relevant cgroup CPU throttling; high PSI alone does not identify the offending process.", "CPU-Prozessliste und eventuelle cgroup-Drosselung prüfen; hohes PSI allein benennt den Verursacher nicht."),
    ("Possible sustained full memory stalls", "Möglicher dauerhafter vollständiger Speicherengpass"),
    ("Possible sustained memory contention", "Möglicher dauerhafter Speicherengpass"),
    ("Memory {} stalls: {}% (10s), {}% (60s), persistent in at least 6 of 8 recent readings.", "Speicher-{}-Wartezeit: {}% (10s), {}% (60s), anhaltend in mindestens 6 der letzten 8 Messungen."),
    ("Compare RAM/available memory and the relevant cgroup memory limit; PSI cannot prove which process or allocation caused it.", "RAM, freien Speicher und cgroup-Limit vergleichen; PSI beweist nicht, welcher Prozess oder welche Anforderung die Ursache ist."),
    ("Possible sustained full I/O stalls", "Möglicher dauerhafter vollständiger E/A-Engpass"),
    ("Possible sustained I/O contention", "Möglicher dauerhafter E/A-Engpass"),
    ("I/O {} stalls: {}% (10s), {}% (60s), persistent in at least 6 of 8 recent readings.", "E/A-{}-Wartezeit: {}% (10s), {}% (60s), anhaltend in mindestens 6 der letzten 8 Messungen."),
    ("Inspect block device throughput and waiting processes; pressure does not identify a particular disk or application.", "Datenträgerdurchsatz und wartende Prozesse prüfen; der Druck benennt weder Datenträger noch Anwendung."),
    ("No session samples collected yet", "Noch keine Messwerte in dieser Sitzung"),
    ("Session sampler history is not aligned", "Sitzungsverlauf ist nicht konsistent"),
    ("Enter an absolute destination path", "Absoluten Zielpfad eingeben"),
    ("Destination must end in .csv or .json", "Ziel muss auf .csv oder .json enden"),
    ("Followed process has no samples yet", "Der verfolgte Prozess hat noch keine Messwerte"),
    ("Process-follow history is not aligned", "Prozessverlauf ist nicht konsistent"),
    ("CPU load", "CPU-Last"),
    ("Screen layout designer", "Bildschirm-Layout-Designer"),
    ("Compose pages from safe, live-data widgets. A draft is only applied when valid; export the appearance above to save a new RicePack file.", "Seiten aus sicheren Widgets mit Live-Daten zusammenstellen. Ein Entwurf gilt nur, wenn er gültig ist; zum Speichern das Aussehen oben als RicePack exportieren."),
    ("Open layout designer", "Layout-Designer öffnen"),
    ("Reset draft from active layout", "Entwurf aus aktivem Layout neu"),
    ("Discard draft", "Entwurf verwerfen"),
    ("Apply to this session", "Für diese Sitzung anwenden"),
    ("Compact below (inner px)", "Kompakt unter (px)"),
    ("Add screen", "Seite hinzufügen"),
    ("Remove screen", "Seite entfernen"),
    ("Title", "Titel"),
    ("Standard / large", "Standard / groß"),
    ("Compact fallback", "Kompakte Variante"),
    ("Copy standard widgets as starting point", "Standard-Widgets als Ausgangspunkt kopieren"),
    ("No compact override. The standard widgets will remain visible at all widths.", "Keine kompakte Variante. Die Standard-Widgets bleiben bei jeder Breite sichtbar."),
    ("Widget limit reached (16 per screen).", "Widget-Grenze erreicht (16 pro Seite)."),
    ("Valid screen layout applied for this session. Export current appearance to save it as a new RicePack.", "Layout für diese Sitzung angewendet. Zum Speichern das Aussehen als neues RicePack exportieren."),
    ("Layout not applied: {}", "Layout nicht angewendet: {}"),
    ("Heading", "Überschrift"),
    ("Metric", "Messwert"),
    ("Gauge", "Anzeige"),
    ("Toolbar", "Werkzeugleiste"),
    ("Move up", "Nach oben"),
    ("Move down", "Nach unten"),
    ("Remove ×", "Entfernen ×"),
    ("Network receive", "Netzwerk Empfang"),
    ("Network send", "Netzwerk Senden"),
    ("Network receive / send · B/s", "Netzwerk Empfang / Senden · B/s"),
    ("Disk read / write · B/s", "Lesen / Schreiben · B/s"),
    ("Metrics (1–5)", "Messwerte (1–5)"),
    ("Built-in actions only (1–3)", "Nur eingebaute Aktionen (1–3)"),
    ("Refresh", "Aktualisieren"),
    ("Search", "Suchen"),
    ("Confirm end process", "Prozess beenden (mit Rückfrage)"),
    ("Process columns; Name is required for safe selection", "Prozessspalten; Name ist für sichere Auswahl nötig"),
    ("History graph", "Verlaufsdiagramm"),
    ("Status strip", "Statusleiste"),
    ("Process list", "Prozessliste"),
    ("Services", "Dienste"),
    ("Settings", "Einstellungen"),
    ("your system, in its element", "dein System in seinem Element"),
    ("↻  Refresh", "↻  Aktualisieren"),
    ("Read fresh Linux /proc data (F5)", "Linux-Daten aus /proc neu lesen (F5)"),
    ("EXPLORE", "ENTDECKEN"),
    ("Live", "Live"),
    ("{} running processes", "{} laufende Prozesse"),
    ("Memory {}%", "Speicher {}%"),
    ("Gathering live system information…", "Systemdaten werden erfasst…"),
    ("Linux /proc · live", "Linux /proc · live"),
    ("PROCESS GARDEN", "PROZESSGARTEN"),
    ("Every little thing that's running.", "Jedes kleine Ding, das gerade läuft."),
    ("Search process, user or PID…", "Prozess, Benutzer, PID suchen…"),
    ("Reverse sort order", "Sortierreihenfolge umkehren"),
    ("Group child processes under parents", "Kindprozesse unter ihren Eltern gruppieren"),
    ("Reading processes from Linux /proc…", "Prozesse werden aus /proc gelesen…"),
    ("{} processes in view", "{} Prozesse angezeigt"),
    ("Selected: {} · PID {}", "Ausgewählt: {} · PID {}"),
    ("Inspect ↗", "Prüfen ↗"),
    ("End task…", "Task beenden…"),
    ("Select a row to inspect or manage it", "Zeile zum Prüfen oder Verwalten wählen"),
    ("Try a different name, PID or filter.", "Anderen Namen, PID oder Filter versuchen."),
    ("Waiting for live CPU and memory samples…", "Warte auf CPU- und Speicherwerte…"),
    ("SYSTEM VITALS", "SYSTEMWERTE"),
    ("A breath of fresh data, every second.", "Jede Sekunde eine frische Brise Daten."),
    ("{} of {}", "{} von {}"),
    ("CPU ACTIVITY", "CPU-AKTIVITÄT"),
    ("{}% · {} logical cores", "{}% · {} logische Kerne"),
    ("PHYSICAL MEMORY", "ARBEITSSPEICHER"),
    ("DISK ACTIVITY", "DATENTRÄGER"),
    ("Read {}  ·  Write {}", "Lesen {}  ·  Schreiben {}"),
    ("NETWORK FLOW", "NETZWERKFLUSS"),
    ("Receive {}  ·  Send {}", "Empfangen {}  ·  Senden {}"),
    ("Live Linux measurements · uptime {} · {} graph samples retained", "Live-Messwerte · Betriebszeit {} · {} Messpunkte gespeichert"),
    ("Reading real network counters…", "Netzwerkzähler werden gelesen…"),
    ("CONNECTED WORLD", "VERNETZTE WELT"),
    ("Follow the flow of information.", "Folge dem Fluss der Daten."),
    ("NETWORK ACTIVITY · ALL NON-LOOPBACK INTERFACES", "NETZWERKAKTIVITÄT · ALLE SCHNITTSTELLEN OHNE LOOPBACK"),
    ("Measured bytes per second · receive (blue) / send (green)", "Gemessene Bytes pro Sekunde · Empfang (blau) / Senden (grün)"),
    ("RECEIVING", "EMPFANG"),
    ("SENDING", "SENDEN"),
    ("SAMPLES", "MESSWERTE"),
    ("System-wide traffic, not per-process usage. Virtual interfaces may cause double-counting; connection state and link speed are not inferred.", "Verkehr des ganzen Systems, nicht je Prozess. Virtuelle Schnittstellen können doppelt zählen; Verbindungsstatus und Geschwindigkeit werden nicht abgeleitet."),
    ("Applications · current user's Linux processes (not a window list)", "Anwendungen · Linux-Prozesse des Benutzers (keine Fensterliste)"),
    ("Reading processes…", "Prozesse werden gelesen…"),
    ("Task", "Task"),
    ("No current-user processes match the filter.", "Keine eigenen Prozesse passen zum Filter."),
    ("New Task…", "Neuer Task…"),
    ("Switch To", "Wechseln zu"),
    ("Window activation needs a compositor-specific integration.", "Fensterwechsel braucht eine Integration des jeweiligen Compositors."),
    ("Properties…", "Eigenschaften…"),
    ("End Task", "Task beenden"),
    ("Task Manager", "Task-Manager"),
    ("Activity Monitor", "Aktivitätsanzeige"),
    ("Restore", "Verkleinern"),
    ("Minimize", "Minimieren"),
    ("Maximize", "Maximieren"),
    ("Close", "Schließen"),
    ("File", "Datei"),
    ("New Task (Run…)", "Neuer Task (Ausführen…)"),
    ("Refresh now   F5", "Aktualisieren   F5"),
    ("Close Taskotto", "Taskotto schließen"),
    ("Options", "Optionen"),
    ("Show processes from all users", "Prozesse aller Benutzer anzeigen"),
    ("Update speed", "Aktualisierungsrate"),
    ("Low-overhead active: minimum 3 s actual interval", "Sparmodus aktiv: tatsächlich mindestens 3 s"),
    ("High (0.5 s)", "Hoch (0,5 s)"),
    ("Normal (1.5 s)", "Normal (1,5 s)"),
    ("Low (5 s)", "Niedrig (5 s)"),
    ("Very low (10 s)", "Sehr niedrig (10 s)"),
    ("View", "Ansicht"),
    ("Find processes…    Ctrl+F", "Prozesse suchen…    Strg+F"),
    ("Process tree", "Prozessbaum"),
    ("I/O column", "E/A-Spalte"),
    ("User column", "Benutzerspalte"),
    ("Customize appearance…", "Darstellung anpassen…"),
    ("Help", "Hilfe"),
    ("About Taskotto", "Über Taskotto"),
    ("Taskotto {} · Linux task manager · built with Rust", "Taskotto {} · Linux-Task-Manager · in Rust gebaut"),
    ("Networking", "Netzwerk"),
    ("App history", "App-Verlauf"),
    ("Startup", "Autostart"),
    ("Custom vertical layout", "Eigenes Hochformat-Layout"),
    ("Processes: {}", "Prozesse: {}"),
    ("CPU Usage: {}%", "CPU-Auslastung: {}%"),
    ("Commit Charge: {}K / {}K", "Zugesichert: {}K / {}K"),
    ("Memory Usage: {}%", "Speicher: {}%"),
    ("{} processes   ·   CPU {}%   ·   Memory {}%", "{} Prozesse   ·   CPU {}%   ·   Speicher {}%"),
    ("End Process", "Prozess beenden"),
    ("End task", "Task beenden"),
    ("Memory footprint", "Speicherbedarf"),
    ("Disk I/O", "Datenträger"),
    ("Process ID", "Prozess-ID"),
    ("‹  Tasks", "‹  Tasks"),
    ("Return to the task list", "Zurück zur Taskliste"),
    ("Task manager", "Task-Manager"),
    ("Taskotto tools", "Taskotto-Werkzeuge"),
    ("More", "Mehr"),
    ("More tools and options", "Weitere Werkzeuge und Optionen"),
    ("Search tasks", "Tasks suchen"),
    ("Tasks", "Tasks"),
    ("Network activity", "Netzwerkaktivität"),
    ("All users' processes", "Prozesse aller Benutzer"),
    ("Kernel threads", "Kernel-Threads"),
    ("Disk I/O column", "Datenträgerspalte"),
    ("Update interval", "Aktualisierungsintervall"),
    ("Fast · 0.5 s", "Schnell · 0,5 s"),
    ("Normal · 1.5 s", "Normal · 1,5 s"),
    ("Slow · 5 s", "Langsam · 5 s"),
    ("Very slow · 10 s", "Sehr langsam · 10 s"),
    ("New task…", "Neuer Task…"),
    ("Settings…", "Einstellungen…"),
    ("{} Linux processes", "{} Linux-Prozesse"),
    ("End process", "Prozess beenden"),
    ("End the selected Linux process (asks for confirmation)", "Gewählten Prozess beenden (mit Rückfrage)"),
    ("All tasks", "Alle Tasks"),
    ("My tasks", "Meine Tasks"),
    ("Reading Linux processes…", "Linux-Prozesse werden gelesen…"),
    ("No matching tasks", "Keine passenden Tasks"),
    ("Try a different search or filter.", "Andere Suche oder anderen Filter versuchen."),
    ("System performance", "Systemleistung"),
    ("Live Linux CPU, memory and disk activity", "Aktuelle CPU-, Speicher- und Datenträgeraktivität"),
    ("Sampling system activity…", "Systemaktivität wird gemessen…"),
    ("{} logical CPUs", "{} logische CPUs"),
    ("{} of {} used", "{} von {} belegt"),
    ("Blue: read · Green: write · bytes/s", "Blau: Lesen · Grün: Schreiben · Bytes/s"),
    ("Values come from Linux procfs; no simulated ChromeOS hardware counters.", "Werte aus Linux-procfs; keine nachgeahmten ChromeOS-Hardwarezähler."),
    ("Combined system traffic excluding loopback · not individual task traffic", "Gesamter Systemverkehr ohne Loopback · nicht je Task"),
    ("Sampling network activity…", "Netzwerkaktivität wird gemessen…"),
    ("Live traffic", "Aktueller Verkehr"),
    ("Receive / Send", "Empfangen / Senden"),
    ("Received  {}", "Empfangen  {}"),
    ("Sent  {}", "Gesendet  {}"),
    ("Blue: received · Green: sent · bytes/s · Virtual interfaces can double-count traffic.", "Blau: empfangen · Grün: gesendet · Bytes/s · Virtuelle Schnittstellen können doppelt zählen."),
    ("Sort by {}", "Nach {} sortieren"),
    ("End process…", "Prozess beenden…"),
    ("Close Program", "Programm schließen"),
    ("Memory: {}%", "Speicher: {}%"),
    ("Reading Linux system information...", "Systemdaten werden gelesen..."),
    ("Select a program and click End Task to close it.", "Programm wählen und zum Schließen auf Task beenden klicken."),
    ("Shows Linux processes owned by you, not desktop windows.", "Zeigt deine Linux-Prozesse, keine Fenster."),
    ("Running programs:", "Laufende Programme:"),
    ("Reading /proc...", "/proc wird gelesen..."),
    ("No matching user processes.", "Keine passenden Prozesse."),
    ("Send SIGTERM after PID-safe confirmation", "SIGTERM nach Rückfrage senden"),
    ("New Task...", "Neuer Task..."),
    ("Tools >>", "Extras >>"),
    ("Taskotto {} · Windows 98-inspired Linux process manager", "Taskotto {} · Linux-Prozessmanager im Stil von Windows 98"),
    ("{} running user processes  ·  Ctrl+F: advanced search  ·  F5: refresh", "{} eigene Prozesse  ·  Strg+F: erweiterte Suche  ·  F5: aktualisieren"),
    ("PID {}  ·  {}  ·  double-click for details", "PID {}  ·  {}  ·  Doppelklick für Details"),
    ("Processes (Linux)", "Prozesse (Linux)"),
    ("Find name or PID (Ctrl+F)", "Name oder PID (Strg+F)"),
    ("Clear", "Leeren"),
    ("Image Name", "Abbildname"),
    ("Memory (RSS)", "Speicher (RSS)"),
    ("No matching processes. Try clearing your search.", "Keine passenden Prozesse. Suche leeren."),
    ("Details...", "Details..."),
    ("Reading Linux data…", "Linux-Daten werden gelesen…"),
    ("Waiting for measured CPU/memory data…", "Warte auf CPU- und Speicherwerte…"),
    ("Refresh now", "Jetzt aktualisieren"),
    ("Could not request a monitor refresh", "Aktualisierung konnte nicht angefordert werden"),
    ("Search processes", "Prozesse suchen"),
    ("End selected process…", "Gewählten Prozess beenden…"),
    ("Requires PID-safe confirmation", "Mit Rückfrage und PID-Prüfung"),
    ("Filter name, command, PID or user…", "Name, Befehl, PID, Benutzer filtern…"),
    ("Filter Linux processes…", "Linux-Prozesse filtern…"),
    ("Close search", "Suche schließen"),
    ("Read", "Lesen"),
    ("Write", "Schreiben"),
    ("Waiting for samples…", "Warte auf Messwerte…"),
    ("Common scale: 0–100%", "Gemeinsame Skala: 0–100%"),
    ("Common scale: 0–{}", "Gemeinsame Skala: 0–{}"),
    ("Select a process on the Processes tab to inspect its properties.", "Auf dem Tab Prozesse einen Prozess wählen, um seine Eigenschaften zu sehen."),
    ("{} Properties", "Eigenschaften von {}"),
    ("Identification", "Kennung"),
    ("Command", "Befehl"),
    ("User Name", "Benutzername"),
    ("CPU Usage", "CPU-Auslastung"),
    ("Mem Usage", "Speicher"),
    ("VM Size", "VM-Größe"),
    ("Start Time", "Startzeit"),
    ("Running Time", "Laufzeit"),
    ("Observed process tree", "Erfasster Prozessbaum"),
    ("Processes incl. selected", "Prozesse inkl. Auswahl"),
    ("Combined CPU", "CPU gesamt"),
    ("Summed RSS", "RSS-Summe"),
    ("Visible descendants only. Summed RSS may overlap shared memory; it is not unique physical usage.", "Nur sichtbare Nachkommen. Die RSS-Summe kann geteilten Speicher mehrfach zählen; sie ist kein exklusiv belegter Speicher."),
    ("I/O Counters", "E/A-Zähler"),
    ("Read bytes", "Gelesene Bytes"),
    ("Write bytes", "Geschriebene Bytes"),
    ("Read speed", "Lesen"),
    ("Write speed", "Schreiben"),
    ("Process actions", "Prozessaktionen"),
    ("End Process…", "Prozess beenden…"),
    ("Suspend…", "Anhalten…"),
    ("Resume…", "Fortsetzen…"),
    ("Force End…", "Erzwingen…"),
    ("Actions use your Linux permissions and require confirmation.", "Aktionen nutzen deine Linux-Rechte und fragen vorher nach."),
    ("Energy", "Energie"),
    ("Disk", "Datenträger"),
    ("My Processes", "Meine Prozesse"),
    ("All Processes", "Alle Prozesse"),
    ("Quit the selected process (confirmation required)", "Gewählten Prozess beenden (mit Rückfrage)"),
    ("Inspect the selected process", "Gewählten Prozess prüfen"),
    ("View options", "Darstellungsoptionen"),
    ("All Processes, Hierarchically", "Alle Prozesse, hierarchisch"),
    ("Update Frequency", "Aktualisierungshäufigkeit"),
    ("Very often", "Sehr oft"),
    ("Often", "Oft"),
    ("Normal", "Normal"),
    ("Less often", "Seltener"),
    ("Preferences…", "Einstellungen…"),
    ("ACTIVITY", "AKTIVITÄT"),
    ("CPU LOAD", "CPU-LAST"),
    ("MEMORY USED", "SPEICHER BELEGT"),
    ("CPU ACTIVITY (ENERGY PROXY)", "CPU-AKTIVITÄT (ALS ENERGIEMASS)"),
    ("NETWORK ACTIVITY", "NETZWERKAKTIVITÄT"),
    ("CPU used", "CPU belegt"),
    ("Processes / threads", "Prozesse / Threads"),
    ("Physical Memory", "Physischer Speicher"),
    ("Memory Used", "Speicher belegt"),
    ("Swap Used", "Swap belegt"),
    ("System CPU activity", "CPU-Aktivität"),
    ("Energy Impact", "Energiebedarf"),
    ("Not exposed by /proc", "Nicht in /proc verfügbar"),
    ("Active processes", "Aktive Prozesse"),
    ("Data read/sec", "Gelesen/s"),
    ("Data written/sec", "Geschrieben/s"),
    ("Scope", "Umfang"),
    ("Data received/sec", "Empfangen/s"),
    ("Data sent/sec", "Gesendet/s"),
    ("Non-loopback aggregate", "Summe ohne Loopback"),
    ("Reading Linux activity…", "Aktivität wird gelesen…"),
    ("Process Name", "Prozessname"),
    ("CPU Time", "CPU-Zeit"),
    ("Virtual Mem", "Virt. Speicher"),
    ("Bytes Read", "Gelesen"),
    ("Bytes Written", "Geschrieben"),
    ("Read/sec", "Lesen/s"),
    ("Write/sec", "Schreib./s"),
    ("Reading live Linux processes…", "Linux-Prozesse werden gelesen…"),
    ("Linux process CPU is sampled from /proc; CPU Time is accumulated process time.", "CPU je Prozess wird aus /proc gemessen; CPU-Zeit ist die aufgelaufene Prozesszeit."),
    ("Memory is resident set size (RSS), not macOS compressed or private app memory.", "Speicher ist die Resident Set Size (RSS), nicht komprimierter oder privater App-Speicher wie in macOS."),
    ("Energy Impact and App Nap have no portable Linux equivalent. % CPU shows actual activity, not watts.", "Energiebedarf und App Nap gibt es unter Linux nicht. % CPU zeigt echte Aktivität, keine Watt."),
    ("Per-process disk data is permission-limited /proc/PID/io; N/A means unavailable.", "Datenträgerwerte je Prozess (/proc/PID/io) sind rechtebeschränkt; N/A heißt nicht verfügbar."),
    ("No processes match the current search or filter.", "Keine Prozesse passen zu Suche oder Filter."),
    ("Get Info", "Informationen"),
    ("Quit Process…", "Prozess beenden…"),
    ("Force Quit…", "Sofort beenden…"),
    ("Pause Process…", "Prozess anhalten…"),
    ("Resume Process…", "Prozess fortsetzen…"),
    ("Reading network activity…", "Netzwerkaktivität wird gelesen…"),
    ("Network Activity", "Netzwerkaktivität"),
    ("Linux-wide non-loopback interfaces · true rate samples, not per-process networking", "Alle Schnittstellen außer Loopback · echte Raten, nicht je Prozess"),
    ("Sample history", "Messwerte"),
    ("Interfaces", "Schnittstellen"),
    ("Aggregate, excluding loopback", "Summe ohne Loopback"),
    ("Taskotto does not attribute aggregate /proc/net/dev counters to individual PIDs. Virtual adapters may double-count traffic.", "Taskotto ordnet die Zähler aus /proc/net/dev keinen PIDs zu. Virtuelle Adapter können doppelt zählen."),
    ("Process Information", "Prozessinformationen"),
    ("The selected process has exited or is no longer available.", "Der gewählte Prozess wurde beendet oder ist nicht mehr verfügbar."),
    ("CPU affinity (leader)", "CPU-Zuordnung (Hauptthread)"),
    ("Real Memory (RSS)", "Realer Speicher (RSS)"),
    ("Virtual Memory", "Virtueller Speicher"),
    ("Written bytes", "Geschriebene Bytes"),
    ("Observed process tree (Linux)", "Erfasster Prozessbaum (Linux)"),
    ("{} processes · {}% summed CPU · {} summed RSS", "{} Prozesse · {}% CPU gesamt · {} RSS-Summe"),
    ("Selected PID and visible descendants only. Summed RSS may overlap shared pages; not unique physical memory.", "Nur gewählte PID und sichtbare Nachkommen. Die RSS-Summe kann geteilte Seiten mehrfach zählen; kein exklusiv belegter Speicher."),
    ("Quit…", "Beenden…"),
    ("Linux signals require confirmation; no automatic elevation.", "Linux-Signale erfordern eine Bestätigung; keine automatische Rechteerhöhung."),
    ("Reading system performance…", "Leistungsdaten werden gelesen…"),
    ("All non-loopback interfaces · bytes per second", "Alle Schnittstellen außer Loopback · Bytes pro Sekunde"),
    ("Graph scale: {}", "Diagrammskala: {}"),
    ("Connection status", "Verbindungsstatus"),
    ("Monitored interfaces", "Schnittstellen"),
    ("Data received", "Empfangen"),
    ("Data sent", "Gesendet"),
    ("History samples", "Messwerte"),
    ("Virtual interfaces can double-count traffic. Link speed and connection state are not inferred from byte counters.", "Virtuelle Schnittstellen können doppelt zählen. Geschwindigkeit und Verbindungsstatus werden nicht aus Byte-Zählern abgeleitet."),
    ("{}%  ·  {} cores", "{}%  ·  {} Kerne"),
    ("Read {}", "Lesen {}"),
    ("Rx {}", "Empf. {}"),
    ("Show detailed live history", "Ausführlichen Verlauf anzeigen"),
    ("CPU utilization · percentage over time", "CPU-Auslastung · Prozent im Zeitverlauf"),
    ("Physical memory use · percentage over time", "Speicherauslastung · Prozent im Zeitverlauf"),
    ("Block device throughput · bytes per second", "Datenträgerdurchsatz · Bytes pro Sekunde"),
    ("Received and transmitted throughput · bytes per second", "Empfangs- und Sendedurchsatz · Bytes pro Sekunde"),
    ("Live · rolling history", "Live · laufender Verlauf"),
    ("Oldest sample", "Ältester Wert"),
    ("Utilization", "Auslastung"),
    ("Logical processors", "Logische Prozessoren"),
    ("Up time", "Betriebszeit"),
    ("Logical processors · current load", "Logische Prozessoren · aktuelle Last"),
    ("In use", "Belegt"),
    ("Available", "Verfügbar"),
    ("Installed / visible", "Installiert"),
    ("Swap", "Swap"),
    ("Scale", "Skala"),
    ("Blue-green curves: read and write. Block-layer totals, not per-filesystem I/O.", "Blaugrüne Kurven: Lesen und Schreiben. Summen der Blockschicht, nicht je Dateisystem."),
    ("Blue-green curves: receive and send. Virtual interfaces can double-count traffic.", "Blaugrüne Kurven: Empfang und Senden. Virtuelle Schnittstellen können doppelt zählen."),
    ("PF Usage (RAM)", "Auslagerung (RAM)"),
    ("Totals", "Insgesamt"),
    ("Physical Memory (K)", "Realer Speicher (KB)"),
    ("Total", "Gesamt"),
    ("Swap (K)", "Swap (KB)"),
    ("{} History", "Verlauf: {}"),
    ("PROCESS NAME", "PROZESSNAME"),
    ("STATUS", "STATUS"),
    ("Cycle the sort column", "Sortierspalte wechseln"),
    ("Desc", "Ab"),
    ("Asc", "Auf"),
    ("Freeze", "Fixieren"),
    ("Keep the current visible order; Ctrl+Shift+Space", "Aktuelle Reihenfolge beibehalten; Strg+Umschalt+Leertaste"),
    ("Sort by this column", "Nach dieser Spalte sortieren"),
    ("NO MATCHING PROCESSES", "KEINE PASSENDEN PROZESSE"),
    ("Terminate process // Kill", "Prozess abschießen // Kill"),
    ("Force kill the selected process (SIGKILL)", "Gewählten Prozess sofort beenden (SIGKILL)"),
    ("Ask the selected process to exit (SIGTERM)", "Gewählten Prozess zum Beenden auffordern (SIGTERM)"),
    ("Process list // More", "Prozessliste // Mehr"),
    ("Open the full process list", "Vollständige Prozessliste öffnen"),
    ("Resource monitor // More", "Ressourcenmonitor // Mehr"),
    ("Open the performance view", "Leistungsansicht öffnen"),
    ("The first sample has no rate baseline. Network totals can include virtual interfaces; disk activity is block-layer traffic. Storage is the root filesystem.", "Die erste Messung hat noch keine Raten. Netzwerksummen können virtuelle Schnittstellen enthalten; Datenträgeraktivität ist Verkehr der Blockschicht. Speicherplatz gilt für das Wurzeldateisystem."),
    ("DOWNLOAD", "DOWNLOAD"),
    ("UPLOAD", "UPLOAD"),
    ("PEAK RATE", "SPITZE"),
    ("All non-loopback interfaces, bytes per second. Virtual interfaces can double-count traffic; link speed and connection state are not inferred from byte counters.", "Alle Schnittstellen außer Loopback, Bytes/s. Virtuelle Schnittstellen können doppelt zählen; Tempo und Verbindungsstatus werden nicht aus Zählern abgeleitet."),
    ("Reading process owners…", "Prozessbesitzer werden gelesen…"),
    ("OWNERS", "BESITZER"),
    ("TOTAL RSS", "RSS GESAMT"),
    ("No matching process owners.", "Keine passenden Prozessbesitzer."),
    ("{} PROCS   ·   CPU {}%   ·   RSS {}", "{} PROZ.   ·   CPU {}%   ·   RSS {}"),
    ("INSPECT", "PRÜFEN"),
    ("SELECTED PROCESS TELEMETRY", "DATEN DES GEWÄHLTEN PROZESSES"),
    ("NO PROCESS SELECTED", "KEIN PROZESS GEWÄHLT"),
    ("Select a process from Processes, Users, or Apps to inspect live telemetry.", "Unter Prozesse, Benutzer oder Apps einen Prozess wählen, um seine Live-Daten zu sehen."),
    ("GO TO PROCESSES", "ZU DEN PROZESSEN"),
    ("RSS  {}", "RSS  {}"),
    ("IDENTITY & SCHEDULING", "KENNUNG & PLANUNG"),
    ("Nice", "Nice"),
    ("CPUs allowed", "Erlaubte CPUs"),
    ("Started", "Gestartet"),
    ("MEMORY & DISK I/O", "SPEICHER & E/A"),
    ("Resident (RSS)", "Resident (RSS)"),
    ("Virtual", "Virtuell"),
    ("Read total", "Gelesen gesamt"),
    ("Read / sec", "Lesen / s"),
    ("Write / sec", "Schreiben / s"),
    ("★ PROCESS ACTIONS", "★ PROZESSAKTIONEN"),
    ("USER TASKS", "EIGENE TASKS"),
    ("ACTIVE CPU", "CPU AKTIV"),
    ("USER RSS", "EIGENE RSS"),
    ("TASK", "TASK"),
    ("END TASK", "TASK BEENDEN"),
    ("PROCESSES", "PROZESSE"),
    ("{} LOGICAL CPUS", "{} LOGISCHE CPUS"),
    ("Multi-core status · red total · white busiest core", "Alle Kerne · rot gesamt · weiß aktivster Kern"),
    ("MEMORY: {}%", "SPEICHER: {}%"),
    ("Swap: none", "Swap: keiner"),
    ("Swap {} / {}", "Swap {} / {}"),
    ("STORAGE: {}%", "BELEGT: {}%"),
    ("/ · I/O read {} · write {}", "/ · Lesen {} · Schreiben {}"),
    ("STORAGE: UNAVAILABLE", "SPEICHERPLATZ: UNBEKANNT"),
    ("The root filesystem could not be read.", "Das Wurzeldateisystem konnte nicht gelesen werden."),
    ("ALL INTERFACES:", "ALLE SCHNITTSTELLEN:"),
    ("IN ", "REIN "),
    ("  |  OUT ", "  |  RAUS "),
    ("Red in · white out · scale {} · no loopback", "Rot Empfang · weiß Senden · Skala {} · ohne Loopback"),
    ("User processes", "Benutzerprozesse"),
    ("Other processes", "Andere Prozesse"),
    ("Filter processes (Ctrl+F)", "Prozesse filtern (Strg+F)"),
    ("Clear ×", "Leeren ×"),
    ("Loading Linux process information…", "Prozessdaten werden geladen…"),
    ("Clear filter", "Filter löschen"),
    ("I/O Bytes", "E/A-Bytes"),
    ("View process details", "Prozessdetails anzeigen"),
    ("Force kill…", "Sofort beenden…"),
    ("Suspend process…", "Prozess anhalten…"),
    ("Resume process…", "Prozess fortsetzen…"),
    ("Physical Memory: {}%", "Arbeitsspeicher: {}%"),
    ("Reading live Linux system status…", "Systemstatus wird gelesen…"),
    ("Memory (Working Set)", "Arbeitsspeicher"),
    ("Description", "Beschreibung"),
    ("Click to sort", "Zum Sortieren klicken"),
    ("No matching Linux processes.", "Keine passenden Linux-Prozesse."),
    ("Force end process…", "Beenden erzwingen…"),
    ("Description shows the Linux command line; memory is RSS (not Windows private working set).", "Beschreibung zeigt die Befehlszeile; Speicher ist RSS (nicht der private Arbeitssatz wie in Windows)."),
    ("Find a process (Ctrl+F)", "Prozess suchen (Strg+F)"),
    ("Reading current-user processes…", "Eigene Prozesse werden gelesen…"),
    ("No current-user Linux processes match this view.", "Keine eigenen Prozesse passen zu dieser Ansicht."),
    ("Window activation requires compositor-specific support.", "Fensterwechsel braucht Unterstützung des jeweiligen Compositors."),
    ("Current-user Linux processes, not a Wayland/X11 graphical window list.", "Deine Linux-Prozesse, keine Liste grafischer Wayland-/X11-Fenster."),
    ("CPU Usage History", "Verlauf der CPU-Auslastung"),
    ("First {} of {} logical CPU histories", "Erste {} von {} Verläufen logischer CPUs"),
    ("Physical Memory Usage History", "Verlauf der Speicherauslastung"),
    ("Physical Memory (MB)", "Realer Speicher (MB)"),
    ("In Use", "Belegt"),
    ("System", "System"),
    ("Up Time", "Betriebszeit"),
    ("Swap (MB)", "Swap (MB)"),
    ("Performance data from Linux /proc. Memory uses available-page accounting; no Windows commit/kernel counters are invented.", "Leistungsdaten aus /proc. Speicher zählt verfügbare Seiten; keine erfundenen Windows-Kernelzähler."),
    ("Reading network rates…", "Netzwerkraten werden gelesen…"),
    ("Network Utilization History", "Verlauf der Netzwerkauslastung"),
    ("Graph scale", "Diagrammskala"),
    ("Source", "Quelle"),
    ("Non-loopback interfaces (aggregate)", "Schnittstellen ohne Loopback (Summe)"),
    ("Bytes/second, not an invented link utilization %. Virtual interfaces may double-count traffic.", "Bytes/Sekunde, keine erfundene Leitungsauslastung in %. Virtuelle Schnittstellen können doppelt zählen."),
    ("Reading Linux users…", "Benutzer werden gelesen…"),
    ("Linux process owners (UIDs), not verified Windows-style desktop login sessions. RSS can include shared pages.", "Besitzer der Linux-Prozesse (UIDs), keine geprüften Anmeldesitzungen wie in Windows. RSS kann geteilte Seiten enthalten."),
    ("User services · systemd", "Benutzerdienste · systemd"),
    ("Reading systemd user service units…", "Benutzerdienste werden gelesen…"),
    ("systemd --user unavailable", "systemd --user nicht verfügbar"),
    ("No user service units loaded.", "Keine Benutzerdienste geladen."),
    ("Unit state", "Unit-Status"),
    ("Read-only Linux user units; no invented Windows service PID, group or service-control privileges.", "Linux-Benutzerdienste, nur lesend; keine erfundenen Windows-Dienst-PIDs, Gruppen oder Steuerrechte."),
    ("Process Properties", "Prozesseigenschaften"),
    ("Linux process lifetime · currently running processes, not Windows app history", "Lebensdauer laufender Linux-Prozesse, kein App-Verlauf wie in Windows"),
    ("CPU time is accumulated since each process started; exited processes are not retained.", "CPU-Zeit zählt seit Prozessstart; beendete Prozesse werden nicht behalten."),
    ("CPU time", "CPU-Zeit"),
    ("No running processes belong to the current user.", "Keine laufenden Prozesse des aktuellen Benutzers."),
    ("XDG desktop-session autostart · read-only · not boot services", "XDG-Autostart der Desktop-Sitzung · nur lesen · keine Boot-Dienste"),
    ("No XDG autostart desktop files were found in the configured directories.", "Keine XDG-Autostartdateien in den konfigurierten Ordnern gefunden."),
    ("Disabled", "Deaktiviert"),
    ("Configured", "Eingerichtet"),
    ("Configured does not guarantee the current desktop starts an entry (OnlyShowIn, TryExec and desktop policy can restrict it).", "Eingerichtet heißt nicht, dass der Desktop den Eintrag startet (OnlyShowIn, TryExec und Desktop-Regeln können ihn einschränken)."),
    ("Cannot read {}: {}", "{} nicht lesbar: {}"),
    ("Your systemd user services · read-only, not Windows services", "Deine systemd-Benutzerdienste · nur lesen, keine Windows-Dienste"),
    ("Reading user services…", "Benutzerdienste werden gelesen…"),
    ("systemd user service manager unavailable", "systemd-Benutzerdienste nicht verfügbar"),
    ("No user services are loaded in the current systemd manager.", "Keine Benutzerdienste im aktuellen systemd geladen."),
    ("Service query stopped unexpectedly", "Dienstabfrage unerwartet beendet"),
    ("Cannot execute systemctl: {}", "systemctl nicht ausführbar: {}"),
    ("Process owners", "Prozessbesitzer"),
    ("Live Linux processes by owner · not a list of graphical login sessions", "Linux-Prozesse nach Besitzer · keine Liste grafischer Anmeldungen"),
    ("{}   ·   {} processes   ·   CPU {}%   ·   RSS {}", "{}   ·   {} Prozesse   ·   CPU {}%   ·   RSS {}"),
    ("Inspect", "Prüfen"),
    ("Resident totals sum per-process RSS and may count shared mapped pages more than once.", "Summen addieren den RSS je Prozess und können geteilte Seiten mehrfach zählen."),
    ("Apps", "Apps"),
    ("Background processes", "Hintergrundprozesse"),
    ("Linux processes", "Linux-Prozesse"),
    ("Suspended", "Angehalten"),
    ("Run new task", "Neuen Task ausführen"),
    ("Exit", "Beenden"),
    ("Always on top", "Immer im Vordergrund"),
    ("Minimize on use", "Bei Verwendung minimieren"),
    ("Hide when minimized", "Minimiert ausblenden"),
    ("Show full account name", "Vollständigen Kontonamen zeigen"),
    ("Not available in Taskotto", "In Taskotto nicht verfügbar"),
    ("Taskotto settings…", "Taskotto-Einstellungen…"),
    ("Refresh now    F5", "Jetzt aktualisieren    F5"),
    ("Low-overhead: at least 3 s", "Sparmodus: mindestens 3 s"),
    ("High", "Hoch"),
    ("Low", "Niedrig"),
    ("Paused", "Angehalten"),
    ("Pausing the sampler is not supported", "Anhalten der Messung wird nicht unterstützt"),
    ("Group by type", "Nach Typ gruppieren"),
    ("Expand all", "Alle erweitern"),
    ("Collapse all", "Alle reduzieren"),
    ("Status values", "Statuswerte"),
    ("More details", "Mehr Details"),
    ("Fewer details", "Weniger Details"),
    (" · {} processes", " · {} Prozesse"),
    ("Collapse", "Reduzieren"),
    ("Expand", "Erweitern"),
    ("Go to details", "Zu Details wechseln"),
    ("Open file location", "Dateipfad öffnen"),
    ("The executable path is not readable", "Der Programmpfad ist nicht lesbar"),
    ("Could not open {}: {}", "{} konnte nicht geöffnet werden: {}"),
    ("Search online", "Online suchen"),
    ("Properties", "Eigenschaften"),
    ("Not available on Linux; use Go to details", "Unter Linux nicht verfügbar; „Zu Details wechseln“ nutzen"),
    ("No apps detected", "Keine Apps erkannt"),
    ("Apps are matched through installed desktop entries.", "Apps werden über installierte Desktop-Einträge erkannt."),
    ("PID", "PID"),
    ("User name", "Benutzername"),
    ("Processor", "Prozessor"),
    ("Wi-Fi", "WLAN"),
    ("Ethernet", "Ethernet"),
    ("% Utilization", "% Auslastung"),
    ("Memory usage", "Speicherauslastung"),
    ("Disk transfer rate", "Übertragungsrate"),
    ("Throughput", "Durchsatz"),
    ("{} seconds", "{} Sekunden"),
    ("Speed", "Geschwindigkeit"),
    ("Handles", "Handles"),
    ("Maximum speed:", "Max. Takt:"),
    ("Sockets:", "Sockets:"),
    ("Cores:", "Kerne:"),
    ("Logical processors:", "Logische Prozessoren:"),
    ("Virtualization:", "Virtualisierung:"),
    ("Supported", "Unterstützt"),
    ("Not supported", "Nicht unterstützt"),
    ("L1 cache:", "L1-Cache:"),
    ("L2 cache:", "L2-Cache:"),
    ("L3 cache:", "L3-Cache:"),
    ("Memory composition", "Speicheraufteilung"),
    ("Swap in use:", "Swap belegt:"),
    ("Committed:", "Zugesichert:"),
    ("Cached:", "Im Cache:"),
    ("Kernel slab:", "Kernel-Slab:"),
    ("Source:", "Quelle:"),
    ("Block-layer throughput of all devices", "Blockschicht-Durchsatz aller Geräte"),
    ("Active time:", "Aktive Zeit:"),
    ("Not measured by Taskotto", "Wird nicht gemessen"),
    ("Adapter name:", "Adaptername:"),
    ("All interfaces except loopback", "Alle Schnittstellen außer Loopback"),
    ("Link speed:", "Verbindungstempo:"),
    ("Cannot read {}", "{} nicht lesbar"),
    ("invalid autostart file name", "ungültiger Name der Autostartdatei"),
    ("Failed", "Fehlgeschlagen"),
    ("Cannot run {}: {}", "{} nicht ausführbar: {}"),
    ("Resource usage since Taskotto started ({} min ago) for the current user account.", "Ressourcenverbrauch seit dem Start von Taskotto (vor {} Min.) für das aktuelle Benutzerkonto."),
    ("Delete usage history", "Verlauf löschen"),
    ("Windows keeps 30 days; Linux has no such history, so only this session is shown.", "Windows speichert 30 Tage; Linux hat keinen solchen Verlauf, daher nur diese Sitzung."),
    ("No CPU time recorded yet.", "Noch keine CPU-Zeit erfasst."),
    ("Publisher", "Herausgeber"),
    ("Startup impact", "Startauswirkung"),
    ("No XDG autostart entries were found in ~/.config/autostart or /etc/xdg/autostart.", "Keine XDG-Autostarteinträge in ~/.config/autostart oder /etc/xdg/autostart gefunden."),
    ("Not measured", "Nicht gemessen"),
    ("Enabled", "Aktiviert"),
    ("User entry", "Benutzereintrag"),
    ("System entry (edits create a user override)", "Systemeintrag (Änderungen legen eine Benutzerkopie an)"),
    ("no user config directory (HOME unset)", "kein Benutzer-Konfigurationsordner (HOME fehlt)"),
    ("Could not update {}: {}", "{} konnte nicht geändert werden: {}"),
    ("Group", "Gruppe"),
    ("systemd services unavailable: {}", "systemd-Dienste nicht verfügbar: {}"),
    ("Reading systemd services…", "Dienste werden gelesen…"),
    ("systemd reported no services.", "systemd meldet keine Dienste."),
    ("Session list unavailable ({})", "Sitzungsliste nicht verfügbar ({})"),
    ("Reading signed-in users…", "Angemeldete Benutzer werden gelesen…"),
    ("Enable", "Aktivieren"),
    ("Disable", "Deaktivieren"),
    ("Open Services", "Dienste öffnen"),
    ("Unavailable: Taskotto only lists systemd units and cannot start or stop them", "Nicht verfügbar: Taskotto listet systemd-Units nur auf und kann sie weder starten noch stoppen"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashSet, fs, path::Path};

    /// Literals passed first to `t(` or `tf(` in every source file.
    fn used_keys(dir: &Path, keys: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                used_keys(&path, keys);
                continue;
            }
            if path.file_name().is_some_and(|name| name == "i18n.rs")
                || path.extension().is_none_or(|ext| ext != "rs")
            {
                continue;
            }
            let source = fs::read_to_string(&path).unwrap();
            for call in ["t(", "tf("] {
                for (at, _) in source.match_indices(call) {
                    let before = source[..at].chars().next_back();
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                        continue;
                    }
                    let rest = source[at + call.len()..].trim_start();
                    let Some(literal) = rest.strip_prefix('"') else {
                        continue;
                    };
                    let mut escaped = false;
                    let end = literal
                        .find(|c| {
                            let done = c == '"' && !escaped;
                            escaped = c == '\\' && !escaped;
                            done
                        })
                        .unwrap();
                    keys.push(literal[..end].to_owned());
                }
            }
        }
    }

    #[test]
    fn every_translated_text_has_a_german_entry() {
        let mut keys = Vec::new();
        used_keys(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut keys,
        );
        assert!(
            keys.len() > 500,
            "the source scan found only {}",
            keys.len()
        );
        let known: HashSet<&str> = GERMAN.iter().map(|(english, _)| *english).collect();
        let missing: Vec<_> = keys
            .iter()
            .filter(|k| !known.contains(k.as_str()))
            .collect();
        assert!(missing.is_empty(), "no German for {missing:?}");
    }

    #[test]
    fn placeholders_match_and_keys_are_unique() {
        let mut seen = HashSet::new();
        for (english, german) in GERMAN {
            assert!(seen.insert(english), "duplicate {english}");
            assert!(!german.is_empty(), "empty German for {english}");
            assert_eq!(
                english.matches("{}").count(),
                german.matches("{}").count(),
                "{english}"
            );
        }
    }

    #[test]
    fn english_is_returned_unchanged() {
        for (english, _) in GERMAN {
            assert_eq!(lookup(Lang::En, english), *english);
        }
        assert_eq!(t("Processes"), "Processes");
        assert_eq!(tf("{} of {}", &[&1, &2]), "1 of 2");
        assert_eq!(lookup(Lang::De, "Processes"), "Prozesse");
        assert_eq!(lookup(Lang::De, "not in the table"), "not in the table");
    }

    #[test]
    fn the_first_non_empty_locale_variable_decides() {
        let with = |pairs: &'static [(&str, &str)]| {
            resolve(|key| {
                let found = pairs.iter().find(|(k, _)| *k == key);
                found.map(|(_, v)| (*v).to_owned())
            })
        };
        assert_eq!(with(&[("LANG", "de_DE.UTF-8")]), Lang::De);
        assert_eq!(with(&[("LC_ALL", ""), ("LANG", "de_AT")]), Lang::De);
        assert_eq!(with(&[("LC_ALL", "C"), ("LANG", "de_DE")]), Lang::En);
        assert_eq!(
            with(&[("LC_MESSAGES", "en_US"), ("LANG", "de_DE")]),
            Lang::En
        );
        assert_eq!(with(&[]), Lang::En);
        assert_eq!(with(&[("LANG", "debug")]), Lang::En);
        assert_eq!(with(&[("LANGUAGE", "ro:en")]), Lang::Ro);
        assert_eq!(
            resolve_with_prefs(Language::Auto, |_| None, Some("fr".to_owned())),
            Lang::Fr
        );
        assert_eq!(
            resolve_with_prefs(Language::Auto, |k| (k == "LANGUAGE").then(|| "de:en".to_owned()), Some("es".to_owned())),
            Lang::De
        );
        assert_eq!(lookup(Lang::Fr, "partly English"), "partiellement en anglais");
        assert_eq!(lookup(Lang::Es, "Language"), "Idioma");
    }

    #[test]
    fn romanian_covers_all_german_keys_without_cedillas() {
        let ro_map: HashMap<&str, &str> = crate::i18n_ro::ROMANIAN.iter().copied().collect();
        let mut seen = HashSet::new();
        for (english, _) in crate::i18n_ro::ROMANIAN {
            assert!(seen.insert(english), "duplicate RO key {english}");
        }
        for (english, _) in GERMAN {
            let ro = ro_map
                .get(english)
                .unwrap_or_else(|| panic!("missing RO for {english:?}"));
            assert!(!ro.trim().is_empty(), "empty RO for {english:?}");
            assert_eq!(
                english.matches("{}").count(),
                ro.matches("{}").count(),
                "placeholder mismatch in RO for {english:?}"
            );
            assert!(
                !ro.chars().any(|c| matches!(c, 'ş' | 'ţ' | 'Ş' | 'Ţ')),
                "cedilla in RO for {english:?}: {ro:?}"
            );
        }
    }
}
