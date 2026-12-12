//! Lexical evidence for Smart search. A small, explicit dictionary complements
//! the offline model. Unknown words, codes and names still match literally.
use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

const WINDOW: usize = 32;
const MAX_BYTES: usize = 240;

// Folded spellings in English, German, French, Spanish and Turkish. A compound
// can cover several concepts. Only groups named by the original query expand.
const GROUPS: &[&str] = &[
    "travel trips trip travelling traveling reise reisen geschaftsreise reisekosten reisekostenabrechnung voyage voyages deplacement deplacements viaje viajes seyahat seyahati seyahatler yolculuk",
    "expense expenses expenditure cost costs ausgabe ausgaben kosten spesen reisekosten reisekostenabrechnung frais depense depenses cout couts gasto gastos coste costes masraf masraflar masraflari gider giderler giderleri harcama harcamalar harcamalari",
    "flight flights airfare flug fluge flugticket flugtickets vol vols vuelo vuelos ucus ucuslar ucak",
    "hotel hotels hotelrechnung hotelrechnungen alojamiento alojamientos otel oteller konaklama",
    "invoice invoices billing bill bills rechnung rechnungen hotelrechnung hotelrechnungen facture factures factura facturas fatura faturasi faturalar faturalari",
    "receipt receipts quittung quittungen beleg belege recu recus justificatif justificatifs recibo recibos makbuz makbuzlar fis fisler",
    "payment payments zahlung zahlungen paiement paiements pago pagos odeme odemeler odemeleri",
    "finance finances financial finanzen finanziell finanzielle finanziellen finanzbericht finanzberichte financier financiers financiere financieres finanzas financiero financieros financiera financieras finans finansal mali",
    "budget budgets haushalt haushaltsplan etat presupuesto presupuestos butce butcesi butceler",
    "tax taxes taxation steuer steuern steuererklarung impot impots fiscal fiscalite impuesto impuestos vergi vergiler vergisi",
    "salary salaries payroll gehalt gehalter lohn lohne salaire salaires paie salario salarios nomina nominas maas maaslar ucret ucretler",
    "sales verkauf verkaufe vertrieb vente ventes venta ventas satis satislar satislari",
    "price prices preis preise prix precio precios fiyat fiyatlar fiyatlari",
    "contract contracts agreement agreements vertrag vertrage vereinbarung vereinbarungen contrat contrats accord accords contrato contratos acuerdo acuerdos sozlesme sozlesmesi sozlesmeler sozlesmeleri anlasma anlasmalar",
    "report reports bericht berichte berichten finanzbericht finanzberichte prufbericht prufberichte jahresbericht jahresberichte rapport rapports informe informes rapor raporu raporlar raporlari",
    "annual yearly jahrlich jahrliche jahrlicher jahrlichen jahresbericht jahresberichte annuel annuelle annuels annuelles anual anuales yillik",
    "security sicherheit informationssicherheit sicherheitsprufung sicherheitsprufungen sicherheitsaudit sicherheitsaudits informationssicherheitsaudit informationssicherheitsaudits securite seguridad guvenlik guvenligi guvenliginin",
    "information informations informationssicherheit informationssicherheitsaudit informationssicherheitsaudits informacion bilgi bilgileri",
    "audit audits auditing prufung prufungen prufbericht prufberichte sicherheitsprufung sicherheitsprufungen sicherheitsaudit sicherheitsaudits informationssicherheitsaudit informationssicherheitsaudits auditoria auditorias denetim denetimi denetimleri denetimler denetimlerinin",
    "privacy datenschutz confidentialite privacidad gizlilik",
    "data daten donnees datos veri veriler verileri",
    "insurance versicherung versicherungen assurance assurances seguro seguros sigorta sigortasi",
    "germany deutschland deutschlands allemagne alemania almanya almanyada almanyadaki",
    "turkey turkiye turkiyede turkiyedeki turkei tuerkei turquie turquia",
    "france frankreich frankreichs francia fransa fransada fransadaki",
    "spain spanien spaniens espagne espana ispanya ispanyada ispanyadaki",
    "meeting meetings besprechung besprechungen sitzung sitzungen reunion reunions reuniones toplanti toplantisi toplantilar toplantilari",
    "minutes protokoll protokolle acta actas tutanak tutanagi tutanaklar tutanaklari",
    "project projects projekt projekte projekten projet projets proyecto proyectos proje projesi projeler projeleri",
    "research forschung recherche recherches investigacion investigaciones arastirma arastirmalar arastirmalari",
    "maintenance wartung entretien mantenimiento bakim bakimi",
    "car cars vehicle vehicles automobile automobiles auto autos fahrzeug fahrzeuge voiture voitures vehicule vehicules coche coches vehiculo vehiculos automovil automoviles araba arabalar otomobil arac araclar",
];

const STOP: &str = "\
    the an a and or is are was were by about in at on of to with from for as this that these \
    related conducted \
    der die das dem den des ein eine einem einen einer und oder von zum zur zu uber im am aus fur mit \
    le la les l d un une de des du et ou aux au en sur pour avec dans par \
    el los las y o del sobre para con por \
    ve veya ile icin bir bu da";

// Byte ranges always refer to the original text. Fold each token separately
// so a spelling such as "İSTANBUL" never moves subsequent highlights.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut start = None;
    text.char_indices()
        .chain(std::iter::once((text.len(), '\0')))
        .filter_map(move |(i, ch)| {
            // Preserve common language names like C# and C++ as distinct tokens.
            if ch.is_alphanumeric()
                || (start.is_some()
                    && (matches!(ch, '#' | '+') || (!ch.is_ascii() && is_combining_mark(ch))))
            {
                start.get_or_insert(i);
                None
            } else {
                start.take().map(|at| (at, &text[at..i]))
            }
        })
}

fn fold(word: &str, buf: &mut String) {
    buf.clear();
    if word.is_ascii() {
        buf.push_str(word);
        buf.make_ascii_lowercase();
    } else {
        for c in word.nfd().filter(|c| !is_combining_mark(*c)) {
            match c {
                'ı' => buf.push('i'),
                'ß' | 'ẞ' => buf.push_str("ss"),
                _ => buf.extend(c.to_lowercase()),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Token {
    // Zero means this is an expanded synonym or a non-query word.
    literal: u8,
    concepts: u64,
}

#[derive(Debug)]
pub(super) struct Keywords {
    tokens: HashMap<String, Token>,
    phrase: Vec<u8>,
    count: u32,
}

impl Keywords {
    pub(super) fn new(query: &str) -> Self {
        let mut tokens = HashMap::<String, Token>::new();
        let mut phrase = Vec::new();
        let mut buf = String::new();
        let mut complete = true;
        let mut significant = 0;
        for (at, raw) in words(query) {
            if phrase.len() == WINDOW || at + raw.len() > MAX_BYTES {
                complete = false;
            }
            if raw.len() > MAX_BYTES {
                continue;
            }
            fold(raw, &mut buf);
            let stop = STOP.split_ascii_whitespace().any(|word| word == buf);
            if stop && !complete {
                continue;
            }
            if !stop {
                if significant == WINDOW {
                    break;
                }
                significant += 1;
            }
            let id = tokens.len() as u8 + 1;
            let token = tokens.entry(buf.clone()).or_insert(Token {
                literal: id,
                concepts: 0,
            });
            if complete {
                phrase.push(token.literal);
            }
        }
        if !complete {
            phrase.clear();
        }

        let mut count = 0;
        for group in GROUPS {
            if group
                .split_ascii_whitespace()
                .any(|term| tokens.get(term).is_some_and(|token| token.literal != 0))
            {
                for alias in group.split_ascii_whitespace() {
                    tokens.entry(alias.to_owned()).or_default().concepts |= 1 << count;
                }
                count += 1;
            }
        }
        // Each selected group has at least one literal. The bitset has room
        // for every group plus WINDOW distinct unlisted words.
        const { assert!(GROUPS.len() + WINDOW <= u64::BITS as usize) };
        for (word, token) in &mut tokens {
            if token.concepts == 0 && !STOP.split_ascii_whitespace().any(|w| w == word) {
                token.concepts = 1 << count;
                count += 1;
            }
        }
        Self {
            tokens,
            phrase,
            count,
        }
    }

    pub(super) fn best(&self, text: &str, cancel: &AtomicBool) -> Option<(Range<usize>, f32)> {
        if self.count == 0 || cancel.load(Ordering::Relaxed) {
            return None;
        }
        let mut best = None;
        let mut high = 0.;
        let mut recent = VecDeque::with_capacity(WINDOW);
        let mut buf = String::with_capacity(MAX_BYTES);
        for (at, raw) in words(text) {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            if raw.len() > MAX_BYTES {
                recent.clear();
                continue;
            }
            let word = if raw
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            {
                raw
            } else {
                fold(raw, &mut buf);
                buf.as_str()
            };
            let token = self.tokens.get(word).copied().unwrap_or_default();
            let end = at + raw.len();
            if recent.len() == WINDOW {
                recent.pop_front();
            }
            recent.push_back((at, token));
            if self.phrase.last() == Some(&token.literal) && recent.len() >= self.phrase.len() {
                let start = recent[recent.len() - self.phrase.len()].0;
                if end - start <= MAX_BYTES
                    && self
                        .phrase
                        .iter()
                        .rev()
                        .zip(recent.iter().rev())
                        .all(|(id, (_, item))| *id == item.literal)
                {
                    return Some((start..end, 1.));
                }
            }
            if token.concepts == 0 {
                continue;
            }
            let (mut covered, mut literal) = (0u64, 0u64);
            for (distance, &(start, item)) in recent.iter().rev().enumerate() {
                if end - start > MAX_BYTES {
                    break;
                }
                let direct = if item.literal == 0 { 0 } else { item.concepts };
                if item.concepts & !covered == 0 && direct & !literal == 0 {
                    continue;
                }
                covered |= item.concepts;
                literal |= direct;
                let hits = covered.count_ones();
                if hits * 2 < self.count {
                    continue;
                }
                // Repetition cannot inflate coverage. Complete matches rank
                // above partial ones, then literal wording and shorter spans win.
                let exact = literal.count_ones() as f32 / hits as f32;
                let proximity = 1. - distance as f32 / WINDOW as f32;
                let score = if hits == self.count {
                    0.78 + 0.11 * exact + 0.06 * proximity
                } else {
                    0.48 * hits as f32 / self.count as f32 + 0.08 * exact + 0.10 * proximity
                };
                if score > high {
                    high = score;
                    best = Some((start..end, score));
                }
                if literal.count_ones() == self.count {
                    break;
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit<'a>(query: &str, doc: &'a str) -> Option<(&'a str, f32)> {
        let (span, score) = Keywords::new(query).best(doc, &AtomicBool::new(false))?;
        assert!(span.len() <= MAX_BYTES && (0.0..=1.0).contains(&score));
        Some((&doc[span], score))
    }

    #[test]
    fn exact_phrase_beats_nearby_terms_translations_and_partial_evidence() {
        let phrase = hit("travel expenses", "Travel expenses").unwrap();
        let near = hit("travel expenses", "Expenses related to travel").unwrap();
        let translated = hit("travel expenses", "Frais de déplacement").unwrap();
        let partial = hit("travel expenses", "travel travel travel").unwrap();
        assert_eq!(phrase.1, 1.);
        assert!(phrase.1 > near.1 && near.1 > translated.1 && translated.1 > partial.1);
        assert_eq!(
            hit("travel expenses", "Travel today. Travel\nexpenses!")
                .unwrap()
                .0,
            "Travel\nexpenses"
        );
        assert_eq!(
            hit("travel expenses", "Reisekostenabrechnung").unwrap().0,
            "Reisekostenabrechnung"
        );
        assert!(hit("travel", "expenses").is_none());
    }

    #[test]
    fn five_languages_cover_the_same_concepts_without_a_model() {
        let q = "information security audits conducted in Germany";
        for doc in [
            "Prüfungen der Informationssicherheit in Deutschland",
            "Informationssicherheitsaudits in Deutschland",
            "Audits de sécurité de l’information en Allemagne",
            "Auditorías de seguridad de la información en Alemania",
            "Almanya’da bilgi güvenliği denetimleri",
        ] {
            assert!(hit(q, doc).unwrap().1 >= 0.78, "{doc}");
        }
        assert!(hit("gastos de viaje", "Seyahat masrafları").unwrap().1 >= 0.78);
        assert!(hit("finanzberichte", "Financial reports").unwrap().1 >= 0.78);
        assert!(hit(q, "A tour guide to Germany").is_none());
    }

    #[test]
    fn source_offsets_survive_folding_and_syntax_is_never_executed() {
        assert_eq!(hit("IĞDIR", "🎈 élève… Iğdır.").unwrap(), ("Iğdır", 1.));
        assert_eq!(hit("İstanbul", "→ ISTANBUL").unwrap(), ("ISTANBUL", 1.));
        assert_eq!(hit("Straße", "ä STRASSE").unwrap(), ("STRASSE", 1.));
        assert_eq!(
            hit("résumé", "→ re\u{301}sume\u{301}").unwrap(),
            ("re\u{301}sume\u{301}", 1.)
        );
        assert_eq!(hit("XK-154", "XK-1543 ... XK-154").unwrap(), ("XK-154", 1.));
        assert!(hit(".*", "match anything").is_none());
        assert!(hit("C++", "C vs C# and other languages").is_none());
        assert_eq!(hit("C++", "Modern C++").unwrap(), ("C++", 1.));
        assert!(hit("the and of", "the and of").is_none());
        assert!(hit("art", "particular").is_none());
    }

    #[test]
    fn bounded_windows_do_not_count_distant_terms_or_enormous_tokens() {
        let text = format!(
            "alpha {} beta {} gamma",
            "??? ".repeat(1024),
            "x ".repeat(64)
        );
        assert!(hit("alpha beta gamma", &text).is_none());
        assert!(hit(
            "alpha beta gamma",
            &format!("alpha {} beta", "ö".repeat(5000))
        )
        .is_none());
        assert!(Keywords::new("alpha")
            .best("alpha", &AtomicBool::new(true))
            .is_none());
    }
}
