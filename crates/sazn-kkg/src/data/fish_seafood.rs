//! Fish, crustaceans and molluscs.

use crate::ontology::Ingredient;

pub(crate) static INGREDIENTS: &[Ingredient] = &[
    ing!(401, "bacalao", [Fish], ["bacalao", "bacalla", "cod"]),
    ing!(402, "merluza", [Fish], ["merluza", "lluc", "hake"]),
    ing!(
        403,
        "dorada",
        [Fish],
        ["dorada", "orada", "sea bream", "gilthead bream"]
    ),
    ing!(404, "lubina", [Fish], ["lubina", "llobarro", "sea bass"]),
    ing!(
        405,
        "salmonete",
        [Fish],
        ["salmonete", "moll", "red mullet"]
    ),
    ing!(406, "atun", [Fish], ["atun", "tonyina", "tuna"]),
    ing!(
        407,
        "atun-conserva",
        [Fish],
        [
            "atun en conserva",
            "tonyina en conserva",
            "canned tuna",
            "tinned tuna"
        ]
    ),
    ing!(408, "bonito", [Fish], ["bonito", "bonitol"]),
    ing!(409, "sardina", [Fish], ["sardina", "sardine"]),
    ing!(
        410,
        "anchoa",
        [Fish],
        ["anchoa", "anxova", "anchovy", "anchovies"]
    ),
    ing!(
        411,
        "boqueron",
        [Fish],
        ["boqueron", "seito", "fresh anchovy"]
    ),
    ing!(412, "salmon", [Fish], ["salmon", "salmo"]),
    ing!(413, "trucha", [Fish], ["trucha", "truita", "trout"]),
    ing!(414, "rape", [Fish], ["rape", "rap", "monkfish"]),
    ing!(415, "rodaballo", [Fish], ["rodaballo", "remol", "turbot"]),
    ing!(416, "gallo", [Fish], ["gallo", "gall", "john dory"]),
    ing!(417, "lenguado", [Fish], ["lenguado", "llenguado", "sole"]),
    ing!(
        418,
        "pez-espada",
        [Fish],
        ["pez espada", "peix espasa", "emperador", "swordfish"]
    ),
    ing!(419, "arenque", [Fish], ["arenque", "areng", "herring"]),
    ing!(420, "caballa", [Fish], ["caballa", "verat", "mackerel"]),
    ing!(421, "jurel", [Fish], ["jurel", "sorell", "horse mackerel"]),
    ing!(422, "mero", [Fish], ["mero", "anfos", "grouper"]),
    ing!(423, "abadejo", [Fish], ["abadejo", "pollack"]),
    ing!(424, "tilapia", [Fish], ["tilapia"]),
    ing!(425, "panga", [Fish], ["panga", "pangasius"]),
    ing!(426, "surimi", [Fish], ["surimi", "crab sticks"]),
    ing!(427, "anguila", [Fish], ["anguila", "eel"]),
    ing!(428, "congrio", [Fish], ["congrio", "congre", "conger eel"]),
    ing!(429, "hueva", [Fish], ["hueva", "roe", "fish roe"]),
    ing!(430, "caviar", [Fish], ["caviar"]),
    ing!(
        431,
        "salsa-pescado",
        [Fish],
        ["salsa de pescado", "salsa de peix", "fish sauce"]
    ),
    ing!(432, "fletan", [Fish], ["fletan", "halibut"]),
    ing!(433, "corvina", [Fish], ["corvina", "corball"]),
    ing!(434, "besugo", [Fish], ["besugo", "besuc", "red bream"]),
    ing!(435, "pargo", [Fish], ["pargo", "pagre", "red snapper"]),
    ing!(436, "platija", [Fish], ["platija", "llenguadina", "plaice"]),
    ing!(
        437,
        "cabracho",
        [Fish],
        ["cabracho", "rascasse", "red scorpionfish"]
    ),
    ing!(
        438,
        "salmon-ahumado",
        [Fish],
        ["salmon ahumado", "salmo fumat", "smoked salmon"]
    ),
    ing!(
        439,
        "arenque-ahumado",
        [Fish],
        ["arenque ahumado", "areng fumat", "smoked herring"]
    ),
    ing!(440, "mojama", [Fish], ["mojama", "moixama", "cured tuna"]),
    ing!(
        441,
        "ventresca",
        [Fish],
        ["ventresca", "ventresca de atun", "tuna belly"]
    ),
    ing!(
        442,
        "trucha-ahumada",
        [Fish],
        ["trucha ahumada", "truita fumada", "smoked trout"]
    ),
    ing!(
        443,
        "gamba",
        [Crustaceans],
        [
            "gamba",
            "llagosti",
            "llagostins",
            "langostino",
            "camaron",
            "shrimp",
            "prawn",
            "prawns"
        ]
    ),
    ing!(444, "cigala", [Crustaceans], ["cigala", "langoustine"]),
    ing!(
        445,
        "cangrejo",
        [Crustaceans],
        ["cangrejo", "cranc", "crab"]
    ),
    ing!(
        446,
        "langosta",
        [Crustaceans],
        ["langosta", "llagosta", "lobster"]
    ),
    ing!(
        447,
        "bogavante",
        [Crustaceans],
        ["bogavante", "european lobster"]
    ),
    ing!(
        448,
        "necoras",
        [Crustaceans],
        ["necora", "necoras", "velvet crab"]
    ),
    ing!(
        449,
        "percebe",
        [Crustaceans],
        ["percebe", "percebes", "goose barnacle"]
    ),
    ing!(
        450,
        "mejillon",
        [Molluscs],
        ["mejillon", "musclo", "mussel", "mussels"]
    ),
    ing!(
        451,
        "almeja",
        [Molluscs],
        ["almeja", "cloissa", "clam", "clams"]
    ),
    ing!(
        452,
        "berberecho",
        [Molluscs],
        ["berberecho", "escopinya", "cockle"]
    ),
    ing!(453, "ostra", [Molluscs], ["ostra", "oyster"]),
    ing!(
        454,
        "vieira",
        [Molluscs],
        ["vieira", "petxina de pelegri", "scallop"]
    ),
    ing!(
        455,
        "navaja",
        [Molluscs],
        ["navaja", "navalla", "razor clam"]
    ),
    ing!(456, "calamar", [Molluscs], ["calamar", "calamars", "squid"]),
    ing!(
        457,
        "chipiron",
        [Molluscs],
        ["chipiron", "xipiro", "xipirons", "baby squid"]
    ),
    ing!(458, "sepia", [Molluscs], ["sepia", "sipia", "cuttlefish"]),
    ing!(459, "pulpo", [Molluscs], ["pulpo", "pop", "octopus"]),
    ing!(460, "pota", [Molluscs], ["pota", "flying squid"]),
    ing!(
        461,
        "caracol",
        [Molluscs],
        ["caracol", "caragol", "snail", "snails"]
    ),
    ing!(
        462,
        "carabinero",
        [Crustaceans],
        ["carabinero", "carabineros", "scarlet shrimp"]
    ),
    ing!(463, "carpa", [Fish], ["carpa", "carp"]),
    ing!(464, "solla", [Fish], ["solla", "lemon sole"]),
];
