//! Meat, poultry, game and charcuterie.

use crate::ontology::Ingredient;

pub(crate) static INGREDIENTS: &[Ingredient] = &[
    ing!(321, "pollo", [], ["pollo", "pollastre", "chicken"]),
    ing!(
        322,
        "pechuga-pollo",
        [],
        ["pechuga de pollo", "pit de pollastre", "chicken breast"]
    ),
    ing!(
        323,
        "muslo-pollo",
        [],
        ["muslo de pollo", "cuixa de pollastre", "chicken thigh"]
    ),
    ing!(
        324,
        "alitas-pollo",
        [],
        ["alitas de pollo", "ales de pollastre", "chicken wings"]
    ),
    ing!(325, "pavo", [], ["pavo", "gall dindi", "turkey"]),
    ing!(
        326,
        "pechuga-pavo",
        [],
        ["pechuga de pavo", "pit de gall dindi", "turkey breast"]
    ),
    ing!(327, "pato", [], ["pato", "anec", "duck"]),
    ing!(
        328,
        "magret-pato",
        [],
        ["magret de pato", "magret d'anec", "duck breast"]
    ),
    ing!(
        329,
        "confit-pato",
        [],
        ["confit de pato", "confit d'anec", "duck confit"]
    ),
    ing!(330, "foie-gras", [], ["foie gras", "fetge gras"]),
    ing!(331, "conejo", [], ["conejo", "conill", "rabbit"]),
    ing!(332, "liebre", [], ["liebre", "llebre", "hare"]),
    ing!(333, "perdiz", [], ["perdiz", "perdiu", "partridge"]),
    ing!(334, "codorniz", [], ["codorniz", "guatlla", "quail"]),
    ing!(335, "faisan", [], ["faisan", "faisa", "pheasant"]),
    ing!(336, "jabali", [], ["jabali", "senglar", "wild boar"]),
    ing!(337, "venado", [], ["venado", "cervo", "venison"]),
    ing!(338, "avestruz", [], ["avestruz", "estruc", "ostrich"]),
    ing!(339, "cerdo", [], ["cerdo", "porc", "pork"]),
    ing!(
        340,
        "lomo-cerdo",
        [],
        ["lomo de cerdo", "llom de porc", "pork loin"]
    ),
    ing!(
        341,
        "solomillo-cerdo",
        [],
        ["solomillo de cerdo", "filet de porc", "pork tenderloin"]
    ),
    ing!(
        342,
        "costilla-cerdo",
        [],
        ["costilla de cerdo", "costella de porc", "pork ribs"]
    ),
    ing!(343, "panceta", [], ["panceta", "cansalada", "pancetta"]),
    ing!(344, "bacon", [], ["bacon", "beicon"]),
    ing!(
        345,
        "jamon-serrano",
        [],
        ["jamon serrano", "pernil serra", "serrano ham", "cured ham"]
    ),
    ing!(
        346,
        "jamon-iberico",
        [],
        ["jamon iberico", "pernil iberic", "iberian ham"]
    ),
    ing!(
        347,
        "jamon-cocido",
        [],
        ["jamon cocido", "pernil dolc", "cooked ham", "ham"]
    ),
    ing!(348, "chorizo", [], ["chorizo", "xoric"]),
    ing!(
        349,
        "chorizo-fresco",
        [],
        ["chorizo fresco", "xoric fresc", "fresh chorizo"]
    ),
    ing!(350, "salchicha", [], ["salchicha", "salsitxa", "sausage"]),
    ing!(
        351,
        "salchicha-frankfurt",
        [],
        [
            "salchicha frankfurt",
            "salsitxa de frankfurt",
            "frankfurter",
            "hot dog sausage"
        ]
    ),
    ing!(352, "salchichon", [], ["salchichon"]),
    ing!(353, "salami", [], ["salami"]),
    ing!(354, "mortadela", [], ["mortadela", "mortadella"]),
    ing!(
        355,
        "morcilla",
        [],
        [
            "morcilla",
            "botifarra negra",
            "blood sausage",
            "black pudding"
        ]
    ),
    ing!(
        356,
        "butifarra",
        [],
        ["butifarra", "botifarra", "catalan sausage"]
    ),
    ing!(357, "fuet", [], ["fuet"]),
    ing!(358, "sobrasada", [], ["sobrasada", "sobrassada"]),
    ing!(359, "longaniza", [], ["longaniza", "llonganissa"]),
    ing!(360, "ternera", [], ["ternera", "vedella", "beef"]),
    ing!(
        361,
        "solomillo-ternera",
        [],
        [
            "solomillo de ternera",
            "filet de vedella",
            "beef tenderloin"
        ]
    ),
    ing!(
        362,
        "carne-picada",
        [],
        ["carne picada", "carn picada", "minced meat", "ground meat"]
    ),
    ing!(
        363,
        "carne-picada-ternera",
        [],
        [
            "carne picada de ternera",
            "carn picada de vedella",
            "minced beef",
            "ground beef"
        ]
    ),
    ing!(
        364,
        "carne-picada-cerdo",
        [],
        [
            "carne picada de cerdo",
            "carn picada de porc",
            "minced pork",
            "ground pork"
        ]
    ),
    ing!(
        365,
        "chuleton",
        [],
        ["chuleton", "entrecot", "entrecote", "ribeye"]
    ),
    ing!(366, "buey", [], ["buey", "bou", "ox"]),
    ing!(367, "cordero", [], ["cordero", "xai", "lamb"]),
    ing!(
        368,
        "pierna-cordero",
        [],
        ["pierna de cordero", "cama de xai", "leg of lamb"]
    ),
    ing!(369, "lechazo", [], ["lechazo", "suckling lamb"]),
    ing!(
        370,
        "costillas-cordero",
        [],
        [
            "costillas de cordero",
            "costelles de xai",
            "lamb chops",
            "rack of lamb"
        ]
    ),
    ing!(
        371,
        "higado-ternera",
        [],
        [
            "higado de ternera",
            "fetge de vedella",
            "calf liver",
            "beef liver"
        ]
    ),
    ing!(
        372,
        "higado-pollo",
        [],
        ["higado de pollo", "fetge de pollastre", "chicken liver"]
    ),
    ing!(373, "rinon", [], ["rinon", "ronyo", "kidney"]),
    ing!(374, "callos", [], ["callos", "tripa", "tripe"]),
    ing!(
        375,
        "rabo-toro",
        [],
        ["rabo de toro", "cua de bou", "oxtail"]
    ),
    ing!(
        376,
        "manitas-cerdo",
        [],
        ["manitas de cerdo", "garro de porc", "pig trotters"]
    ),
    ing!(
        377,
        "oreja-cerdo",
        [],
        ["oreja de cerdo", "orella de porc", "pig ears"]
    ),
    ing!(
        378,
        "costilla-ternera",
        [],
        ["costilla de ternera", "costella de vedella", "beef ribs"]
    ),
    ing!(
        379,
        "hamburguesa",
        [],
        ["hamburguesa", "hamburger", "burger"]
    ),
    ing!(
        380,
        "albondiga",
        [Gluten, Eggs],
        ["albondiga", "mandonguilla", "meatball", "meatballs"]
    ),
    ing!(
        381,
        "embutido",
        [],
        ["embutido", "embotit", "cold cuts", "charcuterie"]
    ),
    ing!(382, "pate", [], ["pate", "pate de higado", "liver pate"]),
    ing!(383, "cecina", [], ["cecina", "cured beef"]),
    ing!(384, "lacon", [], ["lacon", "cured shoulder"]),
    ing!(385, "gallina", [], ["gallina", "hen", "stewing hen"]),
    ing!(386, "paloma", [], ["paloma", "colom", "pigeon", "squab"]),
    ing!(
        387,
        "conejo-monte",
        [],
        ["conejo de monte", "conill de bosc", "wild rabbit"]
    ),
    ing!(388, "corzo", [], ["corzo", "cabirol", "roe deer"]),
    ing!(389, "ganso", [], ["ganso", "oca", "goose"]),
    ing!(
        390,
        "lengua-ternera",
        [],
        ["lengua de ternera", "llengua de vedella", "beef tongue"]
    ),
    ing!(391, "entrana", [], ["entrana", "entranya", "skirt steak"]),
    ing!(392, "osobuco", [], ["osobuco", "ossobuco", "veal shank"]),
    ing!(
        393,
        "jarrete-ternera",
        [],
        ["jarrete de ternera", "garreta de vedella", "beef shank"]
    ),
    ing!(
        394,
        "codillo-cerdo",
        [],
        ["codillo", "canyol de porc", "pork knuckle"]
    ),
    ing!(
        395,
        "papada-cerdo",
        [],
        ["papada de cerdo", "papada de porc", "pork jowl"]
    ),
    ing!(396, "molleja", [], ["molleja", "pedrer", "gizzard"]),
];
