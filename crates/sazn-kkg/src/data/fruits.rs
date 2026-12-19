//! Fresh and dried fruits.

use crate::ontology::Ingredient;

pub(crate) static INGREDIENTS: &[Ingredient] = &[
    ing!(121, "manzana", [], ["manzana", "poma", "apple"]),
    ing!(
        122,
        "manzana-verde",
        [],
        ["manzana verde", "poma verda", "green apple", "granny smith"]
    ),
    ing!(123, "pera", [], ["pera", "pear"]),
    ing!(124, "platano", [], ["platano", "banana", "banano"]),
    ing!(125, "naranja", [], ["naranja", "taronja", "orange"]),
    ing!(
        126,
        "mandarina",
        [],
        [
            "mandarina",
            "clementina",
            "mandarin",
            "tangerine",
            "clementine"
        ]
    ),
    ing!(127, "limon", [], ["limon", "llimona", "lemon"]),
    ing!(128, "lima", [], ["lima", "llima", "lime"]),
    ing!(129, "pomelo", [], ["pomelo", "aranja", "grapefruit"]),
    ing!(130, "uva", [], ["uva", "raim", "grape", "grapes"]),
    ing!(
        131,
        "pasas",
        [Sulphites],
        ["pasas", "pansa", "panses", "uva pasa", "raisin", "raisins"]
    ),
    ing!(132, "fresa", [], ["fresa", "maduixa", "strawberry"]),
    ing!(133, "frambuesa", [], ["frambuesa", "gerds", "raspberry"]),
    ing!(134, "arandano", [], ["arandano", "nabiu", "blueberry"]),
    ing!(135, "mora", [], ["mora", "zarzamora", "blackberry"]),
    ing!(136, "grosella", [], ["grosella", "currant", "redcurrant"]),
    ing!(
        137,
        "grosella-negra",
        [],
        ["grosella negra", "riber", "blackcurrant"]
    ),
    ing!(138, "melocoton", [], ["melocoton", "pressec", "peach"]),
    ing!(139, "nectarina", [], ["nectarina", "nectarine"]),
    ing!(
        140,
        "albaricoque",
        [],
        ["albaricoque", "albercoc", "apricot"]
    ),
    ing!(141, "ciruela", [], ["ciruela", "pruna", "plum"]),
    ing!(
        142,
        "ciruela-pasa",
        [Sulphites],
        [
            "ciruela pasa",
            "ciruelas pasas",
            "pruna seca",
            "prune",
            "prunes"
        ]
    ),
    ing!(143, "cereza", [], ["cereza", "cirera", "cherry"]),
    ing!(144, "sandia", [], ["sandia", "sindria", "watermelon"]),
    ing!(145, "melon", [], ["melon", "cantaloupe"]),
    ing!(146, "pina", [], ["pina", "pinya", "pineapple"]),
    ing!(147, "kiwi", [], ["kiwi"]),
    ing!(148, "mango", [], ["mango"]),
    ing!(149, "papaya", [], ["papaya"]),
    ing!(150, "aguacate", [], ["aguacate", "alvocat", "avocado"]),
    ing!(151, "higo", [], ["higo", "figa", "fig"]),
    ing!(152, "granada", [], ["granada", "magrana", "pomegranate"]),
    ing!(153, "caqui", [], ["caqui", "kaki", "persimmon"]),
    ing!(154, "chirimoya", [], ["chirimoya", "xirimoia", "cherimoya"]),
    ing!(155, "datil", [], ["datil", "date"]),
    ing!(156, "coco", [], ["coco", "coconut"]),
    ing!(
        157,
        "maracuya",
        [],
        ["maracuya", "maracuja", "passion fruit"]
    ),
    ing!(158, "guayaba", [], ["guayaba", "guava"]),
    ing!(
        159,
        "arandano-rojo",
        [],
        ["arandano rojo", "nabiu vermell", "cranberry"]
    ),
    ing!(160, "membrillo", [], ["membrillo", "codony", "quince"]),
    ing!(161, "nispero", [], ["nispero", "nespra", "loquat"]),
    ing!(162, "litchi", [], ["litchi", "litxi", "lychee"]),
    ing!(163, "carambola", [], ["carambola", "star fruit"]),
    ing!(164, "pitahaya", [], ["pitahaya", "dragon fruit"]),
    ing!(165, "tamarindo", [], ["tamarindo", "tamarind"]),
    ing!(166, "platano-macho", [], ["platano macho", "plantain"]),
    ing!(
        167,
        "naranja-sanguina",
        [],
        ["naranja sanguina", "taronja sanguina", "blood orange"]
    ),
    ing!(
        168,
        "lima-kaffir",
        [],
        ["lima kaffir", "llima kafir", "kaffir lime"]
    ),
    ing!(169, "bergamota", [], ["bergamota", "bergamot"]),
    ing!(170, "yuzu", [], ["yuzu"]),
    ing!(171, "sauco", [], ["sauco", "sabuc", "elderberry"]),
    ing!(
        172,
        "higo-chumbo",
        [],
        ["higo chumbo", "figa de moro", "prickly pear"]
    ),
    ing!(
        173,
        "naranja-amarga",
        [],
        [
            "naranja amarga",
            "taronja amarga",
            "bitter orange",
            "seville orange"
        ]
    ),
    ing!(
        174,
        "orejon",
        [Sulphites],
        [
            "orejon",
            "orejones",
            "albercoc sec",
            "dried apricot",
            "dried apricots"
        ]
    ),
    ing!(175, "guinda", [], ["guinda", "picota", "sour cherry"]),
    ing!(
        176,
        "higo-seco",
        [Sulphites],
        [
            "higo seco",
            "higos secos",
            "figa seca",
            "dried fig",
            "dried figs"
        ]
    ),
];
