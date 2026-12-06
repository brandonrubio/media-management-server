//! Typo-tolerant search ranking.
//!
//! Every query word is compared with every word of an item using several
//! signals: exact match, prefix ("zel" → "Zelda"), substring, edit distance
//! with transpositions ("zelad" → "Zelda"), and trigram overlap for badly
//! mangled words. Adjacent item words are also joined, so "spiderman" finds
//! "Spider-Man". Each query word keeps its best score, and the item's score is
//! the weighted average. Items above [`MIN_SCORE`] are shown, best first, so a
//! near miss still returns something instead of an empty page.
//!
//! This is done in memory, which is fast for a personal collection (tens of
//! thousands of items).

/// Items scoring below this are not shown.
pub const MIN_SCORE: f32 = 0.45;

/// Words that carry little meaning on their own; they count for less.
const STOP_WORDS: &[&str] = &[
    "a", "an", "and", "at", "by", "for", "in", "of", "on", "or", "the", "to", "vs", "with",
];

/// A piece of item text with its importance (1.0 = title).
pub struct Field<'a> {
    text: &'a str,
    weight: f32,
}

impl<'a> Field<'a> {
    pub const fn new(text: &'a str, weight: f32) -> Self {
        Self { text, weight }
    }
}

struct Term {
    chars: Vec<char>,
    weight: f32,
}

/// A prepared search query.
pub struct Query {
    terms: Vec<Term>,
    /// Normalised query words joined by single spaces.
    phrase: String,
}

impl Query {
    pub fn new(input: &str) -> Self {
        let words = tokenize(input);
        let all_stop_words = words.iter().all(|w| STOP_WORDS.contains(&w.as_str()));
        let terms = words
            .iter()
            .map(|w| Term {
                chars: w.chars().collect(),
                weight: if !all_stop_words && STOP_WORDS.contains(&w.as_str()) {
                    0.25
                } else {
                    1.0
                },
            })
            .collect();
        Self {
            terms,
            phrase: words.join(" "),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Scores an item's fields; higher is better, roughly 0.0–1.2.
    pub fn score(&self, fields: &[Field<'_>]) -> f32 {
        if self.terms.is_empty() {
            return 0.0;
        }
        let mut words: Vec<(Vec<char>, f32)> = Vec::new();
        let mut phrase_bonus: f32 = 0.0;
        for field in fields.iter().filter(|f| !f.text.is_empty()) {
            let tokens = tokenize(field.text);
            if format!(" {} ", tokens.join(" ")).contains(&format!(" {} ", self.phrase)) {
                phrase_bonus = phrase_bonus.max(0.2 * field.weight);
            }
            for pair in tokens.windows(2) {
                words.push((
                    format!("{}{}", pair[0], pair[1]).chars().collect(),
                    field.weight,
                ));
            }
            words.extend(tokens.iter().map(|t| (t.chars().collect(), field.weight)));
        }

        let (mut total, mut weight_sum) = (0.0, 0.0);
        for term in &self.terms {
            let best = words
                .iter()
                .map(|(word, weight)| similarity(&term.chars, word) * weight)
                .fold(0.0, f32::max);
            total += best * term.weight;
            weight_sum += term.weight;
        }
        total / weight_sum + phrase_bonus
    }
}

/// Lower-cases, strips accents from common Latin letters, drops apostrophes
/// ("Assassin's" → "assassins") and splits on everything else.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() {
            current.extend(c.to_lowercase().map(fold_accent));
        } else if matches!(c, '\'' | '’') {
            continue;
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn fold_accent(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
        'ç' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
        'ý' | 'ÿ' => 'y',
        'š' => 's',
        'ž' => 'z',
        other => other,
    }
}

/// How alike a query word is to an item word, from 0.0 to 1.0.
fn similarity(query: &[char], word: &[char]) -> f32 {
    if query == word {
        return 1.0;
    }
    let mut best: f32 = 0.0;
    if word.starts_with(query) {
        best = if query.len() >= 3 { 0.9 } else { 0.6 };
    } else if query.len() >= 3 && word.windows(query.len()).any(|w| w == query) {
        best = 0.7;
    }

    let max_edits = match query.len() {
        0..=2 => 0,
        3..=4 => 1,
        5..=8 => 2,
        _ => 3,
    };
    if max_edits > 0 {
        if let Some(d) = bounded_distance(query, word, max_edits) {
            best = best.max(0.85 - 0.15 * d as f32);
        }
        // A typo in a word that is still being typed: "zeld" → "zelda" is a
        // prefix, but "zrld" needs the same treatment.
        if query.len() >= 4 && word.len() > query.len() {
            for len in query.len() - 1..=query.len() + 1 {
                if let Some(d) = word.get(..len).and_then(|p| bounded_distance(query, p, 1)) {
                    best = best.max(0.65 - 0.1 * d as f32);
                }
            }
        }
    }

    if query.len() >= 4 && word.len() >= 4 {
        let overlap = trigram_similarity(query, word);
        if overlap >= 0.4 {
            best = best.max(0.6 * overlap + 0.1);
        }
    }
    best
}

/// Optimal-string-alignment distance (Levenshtein plus adjacent
/// transpositions), or `None` if it exceeds `max`.
fn bounded_distance(a: &[char], b: &[char], max: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let n = b.len();
    let mut before_prev = vec![0; n + 1];
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut current = vec![0; n + 1];
    for i in 1..=a.len() {
        current[0] = i;
        let mut row_min = i;
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut value = (prev[j] + 1)
                .min(current[j - 1] + 1)
                .min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                value = value.min(before_prev[j - 2] + 1);
            }
            current[j] = value;
            row_min = row_min.min(value);
        }
        if row_min > max {
            return None;
        }
        std::mem::swap(&mut before_prev, &mut prev);
        std::mem::swap(&mut prev, &mut current);
    }
    Some(prev[n]).filter(|&d| d <= max)
}

/// Jaccard similarity of the padded character trigrams of two words.
fn trigram_similarity(a: &[char], b: &[char]) -> f32 {
    fn trigrams(word: &[char]) -> Vec<[char; 3]> {
        let padded: Vec<char> = ['^', '^']
            .into_iter()
            .chain(word.iter().copied())
            .chain(['$'])
            .collect();
        let mut grams: Vec<[char; 3]> = padded.windows(3).map(|w| [w[0], w[1], w[2]]).collect();
        grams.sort_unstable();
        grams.dedup();
        grams
    }
    let (a, b) = (trigrams(a), trigrams(b));
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    let union = a.len() + b.len() - shared;
    if union == 0 {
        0.0
    } else {
        shared as f32 / union as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(query: &str, title: &str) -> f32 {
        Query::new(query).score(&[Field::new(title, 1.0)])
    }

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn tokenizes_and_folds() {
        assert_eq!(
            tokenize("Pokémon: Let's Go, Pikachu!"),
            ["pokemon", "lets", "go", "pikachu"]
        );
        assert_eq!(tokenize("Spider-Man 2"), ["spider", "man", "2"]);
    }

    #[test]
    fn edit_distance() {
        assert_eq!(
            bounded_distance(&chars("zelda"), &chars("zelad"), 2),
            Some(1)
        );
        assert_eq!(
            bounded_distance(&chars("kitten"), &chars("sitting"), 3),
            Some(3)
        );
        assert_eq!(
            bounded_distance(&chars("kitten"), &chars("sitting"), 2),
            None
        );
        assert_eq!(bounded_distance(&chars(""), &chars("ab"), 2), Some(2));
    }

    #[test]
    fn tolerates_typos() {
        let title = "The Legend of Zelda: Breath of the Wild";
        for query in [
            "zelda",
            "zelad",
            "zleda",
            "legend of zelda",
            "brath of the wld",
            "zel",
            "breath wild",
        ] {
            assert!(
                score(query, title) >= MIN_SCORE,
                "{query:?} scored {}",
                score(query, title)
            );
        }
        assert!(score("pokmon", "Pokémon Scarlet") >= MIN_SCORE);
        assert!(score("spiderman", "Marvel's Spider-Man 2") >= MIN_SCORE);
        assert!(score("spider man", "Spiderman") >= MIN_SCORE);
        assert!(score("halo infinte", "Halo Infinite") >= MIN_SCORE);
    }

    #[test]
    fn rejects_unrelated() {
        assert!(score("cooking", "The Legend of Zelda") < MIN_SCORE);
        assert!(score("the", "Halo Infinite") < MIN_SCORE);
        assert!(score("xyz", "Hades") < MIN_SCORE);
    }

    #[test]
    fn ranks_closer_matches_higher() {
        let exact = score("mario kart", "Mario Kart 8 Deluxe");
        let partial = score("mario kart", "Super Mario Odyssey");
        let typo = score("mario kart", "Mairo Kart 8 Deluxe");
        assert!(exact > typo && typo > partial, "{exact} {typo} {partial}");
    }

    #[test]
    fn weighs_fields() {
        let q = Query::new("tolkien");
        let in_creator = q.score(&[
            Field::new("The Hobbit", 1.0),
            Field::new("J. R. R. Tolkien", 0.8),
        ]);
        let in_notes = q.score(&[Field::new("Some Book", 1.0), Field::new("not tolkien", 0.5)]);
        assert!(in_creator > in_notes);
    }
}
