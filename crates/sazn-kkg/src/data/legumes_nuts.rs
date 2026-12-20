//! Dried legumes, nuts and seeds.

use crate::ontology::Ingredient;

pub(crate) static INGREDIENTS: &[Ingredient] = &[
    ing!(
        261,
        "lenteja",
        [],
        ["lenteja", "llentia", "lentil", "lentils"]
    ),
    ing!(
        262,
        "lenteja-roja",
        [],
        ["lenteja roja", "llentia vermella", "red lentil"]
    ),
    ing!(
        263,
        "lenteja-pardina",
        [],
        ["lenteja pardina", "llentia pardina", "brown lentil"]
    ),
    ing!(
        264,
        "lenteja-beluga",
        [],
        ["lenteja beluga", "llentia beluga", "beluga lentil"]
    ),
    ing!(
        265,
        "garbanzo",
        [],
        ["garbanzo", "cigro", "chickpea", "chickpeas"]
    ),
    ing!(
        266,
        "alubia-blanca",
        [],
        [
            "alubia blanca",
            "alubia",
            "judia blanca",
            "mongeta seca",
            "mongetes seques",
            "white bean",
            "cannellini bean"
        ]
    ),
    ing!(
        267,
        "alubia-roja",
        [],
        [
            "alubia roja",
            "mongeta vermella",
            "red kidney bean",
            "kidney bean"
        ]
    ),
    ing!(
        268,
        "alubia-pinta",
        [],
        ["alubia pinta", "mongeta pinta", "pinto bean"]
    ),
    ing!(
        269,
        "alubia-negra",
        [],
        ["alubia negra", "mongeta negra", "black bean"]
    ),
    ing!(270, "azuki", [], ["azuki", "mongeta azuki", "adzuki bean"]),
    ing!(271, "haba", [], ["haba", "fava", "broad bean", "fava bean"]),
    ing!(
        272,
        "guisante-seco",
        [],
        ["guisante seco", "pesol sec", "split pea", "dried peas"]
    ),
    ing!(
        273,
        "guisante-lima",
        [],
        [
            "judia de lima",
            "mongeta de lima",
            "lima bean",
            "butter bean"
        ]
    ),
    ing!(
        274,
        "caupi",
        [],
        ["caupi", "mongeta de l'ull negre", "black-eyed pea"]
    ),
    ing!(275, "soja", [Soy], ["soja", "soya", "soybean", "soy beans"]),
    ing!(
        276,
        "soja-texturizada",
        [Soy],
        [
            "soja texturizada",
            "soja texturitzada",
            "textured soy protein",
            "soy mince"
        ]
    ),
    ing!(277, "tofu", [Soy], ["tofu"]),
    ing!(278, "tempeh", [Soy], ["tempeh"]),
    ing!(279, "edamame", [Soy], ["edamame"]),
    ing!(280, "miso", [Soy], ["miso", "pasta de miso"]),
    ing!(
        281,
        "cacahuete",
        [Peanuts],
        ["cacahuete", "cacauet", "peanut", "peanuts", "mani"]
    ),
    ing!(
        282,
        "crema-cacahuete",
        [Peanuts],
        [
            "crema de cacahuete",
            "crema de cacauet",
            "mantequilla de cacahuete",
            "peanut butter"
        ]
    ),
    ing!(
        283,
        "almendra",
        [Nuts],
        ["almendra", "ametlla", "almond", "almonds"]
    ),
    ing!(
        284,
        "almendra-laminada",
        [Nuts],
        ["almendra laminada", "ametlla laminada", "flaked almonds"]
    ),
    ing!(
        285,
        "avellana",
        [Nuts],
        ["avellana", "hazelnut", "hazelnuts"]
    ),
    ing!(286, "nuez", [Nuts], ["nuez", "nou", "walnut", "walnuts"]),
    ing!(
        287,
        "anacardo",
        [Nuts],
        ["anacardo", "anacard", "cashew", "cashews"]
    ),
    ing!(
        288,
        "pistacho",
        [Nuts],
        ["pistacho", "festuc", "pistachio", "pistachios"]
    ),
    ing!(
        289,
        "pinon",
        [Nuts],
        ["pinon", "pinyo", "pine nut", "pine nuts"]
    ),
    ing!(
        290,
        "pacana",
        [Nuts],
        ["pacana", "pecana", "pecan", "pecans"]
    ),
    ing!(
        291,
        "nuez-brasil",
        [Nuts],
        [
            "nuez de brasil",
            "nou del brasil",
            "brazil nut",
            "brazil nuts"
        ]
    ),
    ing!(
        292,
        "macadamia",
        [Nuts],
        ["macadamia", "nuez de macadamia", "macadamia nut"]
    ),
    ing!(
        293,
        "castana",
        [],
        ["castana", "castanya", "chestnut", "chestnuts"]
    ),
    ing!(
        294,
        "semilla-girasol",
        [],
        [
            "semilla de girasol",
            "pipas",
            "llavors de gira-sol",
            "sunflower seeds"
        ]
    ),
    ing!(
        295,
        "semilla-calabaza",
        [],
        [
            "semilla de calabaza",
            "llavors de carbassa",
            "pumpkin seeds",
            "pepitas"
        ]
    ),
    ing!(
        296,
        "sesamo",
        [Sesame],
        ["sesamo", "sesam", "sesame", "sesame seeds", "ajonjoli"]
    ),
    ing!(
        297,
        "semilla-amapola",
        [],
        ["semilla de amapola", "llavors de cascall", "poppy seeds"]
    ),
    ing!(
        298,
        "semilla-lino",
        [],
        ["semilla de lino", "llavors de lli", "flaxseed", "linseed"]
    ),
    ing!(
        299,
        "semilla-chia",
        [],
        ["semilla de chia", "llavors de chia", "chia seeds"]
    ),
    ing!(
        300,
        "semilla-mostaza",
        [Mustard],
        ["semilla de mostaza", "llavors de mostassa", "mustard seeds"]
    ),
    ing!(
        301,
        "altramuces",
        [Lupin],
        [
            "altramuces",
            "altramuz",
            "tramussos",
            "lupin",
            "lupins",
            "lupini beans"
        ]
    ),
    ing!(
        302,
        "harina-altramuz",
        [Lupin],
        ["harina de altramuz", "farina de llupi", "lupin flour"]
    ),
    ing!(303, "algarroba", [], ["algarroba", "garrofa", "carob"]),
    ing!(304, "bellota", [], ["bellota", "gla", "acorn"]),
    ing!(305, "chufa", [], ["chufa", "xufa", "tiger nut"]),
    ing!(306, "turron", [Nuts], ["turron", "torro", "nougat"]),
    ing!(307, "mazapan", [Nuts], ["mazapan", "massapa", "marzipan"]),
    ing!(
        308,
        "crema-almendra",
        [Nuts],
        ["crema de almendra", "crema d'ametlla", "almond butter"]
    ),
    ing!(
        309,
        "germinado-alfalfa",
        [],
        ["germinado de alfalfa", "brots d'alfals", "alfalfa sprouts"]
    ),
    ing!(
        310,
        "soja-verde",
        [],
        ["soja verde", "mongeta mung", "mung bean"]
    ),
    ing!(
        311,
        "garrofo",
        [],
        ["garrofo", "garrofon", "ferradura bean"]
    ),
    ing!(
        312,
        "crema-avellana",
        [Nuts],
        ["crema de avellana", "crema d'avellana", "hazelnut spread"]
    ),
    ing!(
        313,
        "castana-agua",
        [],
        ["castana de agua", "castanya d'aigua", "water chestnut"]
    ),
    ing!(
        314,
        "bambu",
        [],
        ["brote de bambu", "brots de bambu", "bamboo shoots"]
    ),
    ing!(
        315,
        "loto",
        [],
        ["raiz de loto", "arrel de lotus", "lotus root"]
    ),
];
