//! Deterministic Latin-ish binomial names.

use std::collections::HashSet;

use crate::rng::Rng;

const GENERA: [&str; 24] = [
    "Velia",
    "Strophe",
    "Brachys",
    "Planctis",
    "Crenella",
    "Tropis",
    "Glycia",
    "Phos",
    "Chloris",
    "Rhodia",
    "Leuce",
    "Melania",
    "Xanthe",
    "Erythra",
    "Cyanor",
    "Ochra",
    "Porphyra",
    "Argyra",
    "Chrysis",
    "Cirra",
    "Nerita",
    "Aster",
    "Thalassa",
    "Littorina",
];

const EPITHETS: [&str; 44] = [
    "vulgaris",
    "minor",
    "major",
    "striata",
    "obscura",
    "lucida",
    "profunda",
    "litoralis",
    "pelagica",
    "benthica",
    "rapax",
    "gracilis",
    "robusta",
    "velox",
    "lenta",
    "nocturna",
    "diurna",
    "viridis",
    "rubra",
    "caerulea",
    "spinosa",
    "pallida",
    "arenosa",
    "fluctua",
    "stranda",
    "nubila",
    "sedens",
    "errans",
    "marmorea",
    "aurata",
    "vorax",
    "timida",
    "maculata",
    "undosa",
    "serrata",
    "tenuis",
    "umbrosa",
    "nitida",
    "vagans",
    "saxicola",
    "algosa",
    "argentea",
    "ferox",
    "placida",
];

/// A unique name, within `genus` when one is given.
pub fn generate_name(rng: &mut Rng, genus: Option<&str>, used: &mut HashSet<String>) -> String {
    let genus = match genus {
        Some(g) => g.to_string(),
        None => unused_genus(rng, used).to_string(),
    };
    let start = rng.range_usize(0, EPITHETS.len());
    for k in 0..EPITHETS.len() {
        let name = format!("{genus} {}", EPITHETS[(start + k) % EPITHETS.len()]);
        if used.insert(name.clone()) {
            return name;
        }
    }
    // A genus with every epithet taken: number the next one.
    let mut n = 2;
    loop {
        let name = format!("{genus} {} {n}", EPITHETS[start]);
        if used.insert(name.clone()) {
            return name;
        }
        n += 1;
    }
}

fn unused_genus(rng: &mut Rng, used: &HashSet<String>) -> &'static str {
    let start = rng.range_usize(0, GENERA.len());
    (0..GENERA.len())
        .map(|k| GENERA[(start + k) % GENERA.len()])
        .find(|g| !used.iter().any(|n| n.split(' ').next() == Some(g)))
        .unwrap_or(GENERA[start])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_binomials() {
        let mut rng = Rng::new(5);
        let mut used = HashSet::new();
        for i in 0..400 {
            let genus = (i % 3 == 0).then_some("Velia");
            let name = generate_name(&mut rng, genus, &mut used);
            assert!(name.split(' ').count() >= 2);
            if genus.is_some() {
                assert!(name.starts_with("Velia "));
            }
        }
        assert_eq!(used.len(), 400);
    }

    #[test]
    fn founders_get_different_genera() {
        let mut rng = Rng::new(6);
        let mut used = HashSet::new();
        let genera: HashSet<String> = (0..GENERA.len())
            .map(|_| generate_name(&mut rng, None, &mut used))
            .map(|n| n.split(' ').next().unwrap().to_string())
            .collect();
        assert_eq!(genera.len(), GENERA.len());
    }

    #[test]
    fn naming_is_deterministic() {
        let run = || {
            let mut rng = Rng::new(7);
            let mut used = HashSet::new();
            (0..30)
                .map(|_| generate_name(&mut rng, None, &mut used))
                .collect::<Vec<_>>()
        };
        assert_eq!(run(), run());
    }
}
