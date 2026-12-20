//! Oils and fats, sweeteners, salt, spices, herbs, condiments, drinks and
//! stocks.

use crate::ontology::Ingredient;

pub(crate) static INGREDIENTS: &[Ingredient] = &[
    ing!(
        531,
        "aceite-oliva",
        [],
        [
            "aceite de oliva",
            "aceite",
            "oli d'oliva",
            "oli",
            "olive oil"
        ],
        915
    ),
    ing!(
        532,
        "aceite-oliva-virgen-extra",
        [],
        [
            "aceite de oliva virgen extra",
            "aove",
            "oli d'oliva verge extra",
            "extra virgin olive oil",
            "evoo"
        ],
        915
    ),
    ing!(
        533,
        "aceite-girasol",
        [],
        ["aceite de girasol", "oli de gira-sol", "sunflower oil"],
        920
    ),
    ing!(
        534,
        "aceite-coco",
        [],
        ["aceite de coco", "oli de coco", "coconut oil"]
    ),
    ing!(
        535,
        "aceite-sesamo",
        [Sesame],
        ["aceite de sesamo", "oli de sesam", "sesame oil"]
    ),
    ing!(
        536,
        "manteca-cerdo",
        [],
        ["manteca de cerdo", "llard de porc", "lard"]
    ),
    ing!(537, "margarina", [], ["margarina", "margarine"]),
    ing!(
        538,
        "aceite-colza",
        [],
        [
            "aceite de colza",
            "oli de colza",
            "rapeseed oil",
            "canola oil"
        ]
    ),
    ing!(
        539,
        "aceite-cacahuete",
        [Peanuts],
        ["aceite de cacahuete", "oli de cacauet", "peanut oil"]
    ),
    ing!(540, "azucar", [], ["azucar", "sucre", "sugar"], 850),
    ing!(
        541,
        "azucar-glas",
        [],
        [
            "azucar glas",
            "sucre en pols",
            "powdered sugar",
            "icing sugar"
        ]
    ),
    ing!(
        542,
        "azucar-moreno",
        [],
        ["azucar moreno", "sucre moreno", "brown sugar"]
    ),
    ing!(
        543,
        "azucar-cana",
        [],
        ["azucar de cana", "sucre de canya", "cane sugar"]
    ),
    ing!(544, "miel", [], ["miel", "mel", "honey"], 1420),
    ing!(
        545,
        "sirope-arce",
        [],
        ["sirope de arce", "xarop d'auro", "maple syrup"]
    ),
    ing!(
        546,
        "sirope-agave",
        [],
        ["sirope de agave", "xarop d'atzavara", "agave syrup"]
    ),
    ing!(547, "melaza", [], ["melaza", "melassa", "molasses"]),
    ing!(548, "panela", [], ["panela", "piloncillo"]),
    ing!(
        549,
        "sirope-glucosa",
        [],
        ["sirope de glucosa", "xarop de glucosa", "glucose syrup"]
    ),
    ing!(550, "fructosa", [], ["fructosa", "fructose"]),
    ing!(
        551,
        "edulcorante",
        [],
        ["edulcorante", "edulcorant", "sweetener"]
    ),
    ing!(552, "stevia", [], ["stevia"]),
    ing!(553, "sal", [], ["sal", "salt"]),
    ing!(554, "sal-marina", [], ["sal marina", "sea salt"]),
    ing!(
        555,
        "sal-gruesa",
        [],
        ["sal gruesa", "sal grossa", "coarse salt"]
    ),
    ing!(
        556,
        "sal-ahumada",
        [],
        ["sal ahumada", "sal fumada", "smoked salt"]
    ),
    ing!(
        557,
        "sal-himalaya",
        [],
        [
            "sal del himalaya",
            "sal rosa",
            "himalayan salt",
            "pink salt"
        ]
    ),
    ing!(
        558,
        "pimienta-negra",
        [],
        ["pimienta negra", "pebre negre", "black pepper"]
    ),
    ing!(
        559,
        "pimienta-blanca",
        [],
        ["pimienta blanca", "pebre blanc", "white pepper"]
    ),
    ing!(
        560,
        "pimienta-cayena",
        [],
        ["pimienta de cayena", "cayena", "cayenne pepper"]
    ),
    ing!(
        561,
        "pimienta-rosa",
        [],
        ["pimienta rosa", "pebre rosa", "pink pepper"]
    ),
    ing!(
        562,
        "pimenton-dulce",
        [],
        [
            "pimenton dulce",
            "pebre vermell dolc",
            "paprika",
            "sweet paprika"
        ]
    ),
    ing!(
        563,
        "pimenton-picante",
        [],
        [
            "pimenton picante",
            "pebre vermell picant",
            "hot paprika",
            "spicy paprika"
        ]
    ),
    ing!(564, "comino", [], ["comino", "comi", "cumin"]),
    ing!(
        565,
        "cilantro-molido",
        [],
        ["cilantro molido", "coriandre molta", "ground coriander"]
    ),
    ing!(566, "canela", [], ["canela", "canyella", "cinnamon"]),
    ing!(567, "clavo", [], ["clavo", "clau", "clove", "cloves"]),
    ing!(
        568,
        "nuez-moscada",
        [],
        ["nuez moscada", "nou moscada", "nutmeg"]
    ),
    ing!(569, "jengibre", [], ["jengibre", "gingebre", "ginger"]),
    ing!(570, "curcuma", [], ["curcuma", "turmeric"]),
    ing!(571, "azafran", [], ["azafran", "safra", "saffron"]),
    ing!(572, "vainilla", [], ["vainilla", "vanilla"]),
    ing!(573, "cardamomo", [], ["cardamomo", "cardamom"]),
    ing!(574, "anis", [], ["anis", "anise", "aniseed"]),
    ing!(
        575,
        "semilla-hinojo",
        [],
        ["semilla de hinojo", "llavors de fonoll", "fennel seeds"]
    ),
    ing!(
        576,
        "curry-polvo",
        [],
        ["curry en polvo", "curri en pols", "curry powder"]
    ),
    ing!(577, "garam-masala", [], ["garam masala"]),
    ing!(
        578,
        "cinco-especias",
        [],
        [
            "cinco especias",
            "cinc especies",
            "five spice",
            "chinese five spice"
        ]
    ),
    ing!(579, "enebro", [], ["enebro", "ginebre", "juniper berry"]),
    ing!(
        580,
        "hoja-curry",
        [],
        ["hoja de curry", "fulla de curri", "curry leaves"]
    ),
    ing!(
        581,
        "laurel",
        [],
        ["laurel", "llorer", "bay leaf", "bay leaves"]
    ),
    ing!(582, "perejil", [], ["perejil", "julivert", "parsley"]),
    ing!(
        583,
        "cilantro",
        [],
        ["cilantro", "coriandre", "coriander", "fresh coriander"]
    ),
    ing!(584, "albahaca", [], ["albahaca", "alfabrega", "basil"]),
    ing!(585, "oregano", [], ["oregano", "orenga"]),
    ing!(586, "tomillo", [], ["tomillo", "farigola", "thyme"]),
    ing!(587, "romero", [], ["romero", "romani", "rosemary"]),
    ing!(588, "eneldo", [], ["eneldo", "anet", "dill"]),
    ing!(
        589,
        "menta",
        [],
        ["menta", "mint", "menta piperita", "peppermint"]
    ),
    ing!(590, "hierbabuena", [], ["hierbabuena", "spearmint"]),
    ing!(591, "estragon", [], ["estragon", "tarragon"]),
    ing!(592, "salvia", [], ["salvia", "sage"]),
    ing!(
        593,
        "hoja-lima-kaffir",
        [],
        [
            "hoja de lima kaffir",
            "fulla de llima kafir",
            "kaffir lime leaves"
        ]
    ),
    ing!(
        594,
        "jengibre-polvo",
        [],
        ["jengibre en polvo", "gingebre en pols", "ground ginger"]
    ),
    ing!(
        595,
        "mostaza-polvo",
        [Mustard],
        ["mostaza en polvo", "mostassa en pols", "mustard powder"]
    ),
    ing!(
        596,
        "vinagre",
        [Sulphites],
        [
            "vinagre",
            "vinagre de vino",
            "vinagre blanc",
            "vinegar",
            "white vinegar"
        ]
    ),
    ing!(
        597,
        "vinagre-balsamico",
        [Sulphites],
        ["vinagre balsamico", "vinagre balsamic", "balsamic vinegar"]
    ),
    ing!(
        598,
        "vinagre-manzana",
        [Sulphites],
        [
            "vinagre de manzana",
            "vinagre de poma",
            "apple cider vinegar"
        ]
    ),
    ing!(
        599,
        "vinagre-arroz",
        [Sulphites],
        ["vinagre de arroz", "vinagre d'arros", "rice vinegar"]
    ),
    ing!(
        600,
        "vinagre-jerez",
        [Sulphites],
        ["vinagre de jerez", "vinagre de xeres", "sherry vinegar"]
    ),
    ing!(
        601,
        "mostaza",
        [Mustard],
        ["mostaza", "mostassa", "mustard"]
    ),
    ing!(
        602,
        "salsa-mostaza",
        [Mustard],
        ["salsa de mostaza", "salsa de mostassa", "mustard sauce"]
    ),
    ing!(
        603,
        "salsa-soja",
        [Soy, Gluten],
        ["salsa de soja", "soy sauce"]
    ),
    ing!(
        604,
        "salsa-ostras",
        [Molluscs, Gluten],
        ["salsa de ostras", "salsa d'ostres", "oyster sauce"]
    ),
    ing!(
        605,
        "salsa-teriyaki",
        [Soy, Gluten],
        ["salsa teriyaki", "teriyaki"]
    ),
    ing!(
        606,
        "salsa-worcestershire",
        [Fish],
        [
            "salsa worcestershire",
            "salsa perrins",
            "worcestershire sauce"
        ]
    ),
    ing!(
        607,
        "tabasco",
        [],
        ["tabasco", "salsa tabasco", "tabasco sauce"]
    ),
    ing!(
        608,
        "salsa-picante",
        [],
        ["salsa picante", "salsa picant", "hot sauce", "chili sauce"]
    ),
    ing!(
        609,
        "salsa-barbacoa",
        [],
        ["salsa barbacoa", "barbecue sauce", "bbq sauce"]
    ),
    ing!(
        610,
        "salsa-holandesa",
        [Eggs],
        ["salsa holandesa", "holandesa", "hollandaise"]
    ),
    ing!(
        611,
        "besamel",
        [Gluten, Milk],
        ["besamel", "bechamel", "salsa bechamel", "bechamel sauce"]
    ),
    ing!(
        612,
        "pesto",
        [Nuts, Milk],
        ["pesto", "salsa pesto", "pesto sauce"]
    ),
    ing!(613, "hummus", [Sesame], ["hummus", "humus"]),
    ing!(
        614,
        "tahini",
        [Sesame],
        ["tahini", "tahina", "tahin", "sesame paste"]
    ),
    ing!(
        615,
        "mermelada",
        [],
        ["mermelada", "melmelada", "jam", "marmalade"]
    ),
    ing!(
        616,
        "crema-cacao",
        [Milk],
        ["crema de cacao", "crema de cacau", "chocolate spread"]
    ),
    ing!(
        617,
        "chocolate-negro",
        [],
        ["chocolate negro", "xocolata negra", "dark chocolate"]
    ),
    ing!(
        618,
        "chocolate-leche",
        [Milk],
        ["chocolate con leche", "xocolata amb llet", "milk chocolate"]
    ),
    ing!(
        619,
        "chocolate-blanco",
        [Milk],
        ["chocolate blanco", "xocolata blanca", "white chocolate"]
    ),
    ing!(
        620,
        "cacao-polvo",
        [],
        ["cacao en polvo", "cacau en pols", "cocoa powder"]
    ),
    ing!(621, "alcaparras", [], ["alcaparras", "taperes", "capers"]),
    ing!(
        622,
        "aceituna",
        [],
        ["aceituna", "oliva", "olive", "olives"]
    ),
    ing!(
        623,
        "aceituna-negra",
        [],
        [
            "aceituna negra",
            "oliva negra",
            "black olive",
            "black olives"
        ]
    ),
    ing!(624, "agua", [], ["agua", "aigua", "water"], 1000),
    ing!(
        625,
        "agua-gas",
        [],
        ["agua con gas", "aigua amb gas", "sparkling water"]
    ),
    ing!(
        626,
        "vino-blanco",
        [Sulphites],
        ["vino blanco", "vi blanc", "white wine"]
    ),
    ing!(
        627,
        "vino-tinto",
        [Sulphites],
        ["vino tinto", "vi negre", "red wine"]
    ),
    ing!(
        628,
        "vino-rosado",
        [Sulphites],
        ["vino rosado", "vi rosat", "rose wine"]
    ),
    ing!(629, "vino", [Sulphites], ["vino", "vi", "wine"]),
    ing!(630, "cava", [Sulphites], ["cava", "champagne", "xampany"]),
    ing!(631, "cerveza", [Gluten], ["cerveza", "cervesa", "beer"]),
    ing!(632, "sidra", [Sulphites], ["sidra", "cider"]),
    ing!(633, "vermut", [Sulphites], ["vermut", "vermouth"]),
    ing!(634, "jerez", [Sulphites], ["jerez", "xeres", "sherry"]),
    ing!(635, "oporto", [Sulphites], ["oporto", "port wine"]),
    ing!(636, "brandy", [], ["brandy", "conac", "cognac"]),
    ing!(637, "ron", [], ["ron", "rom", "rum"]),
    ing!(638, "whisky", [], ["whisky", "whiskey"]),
    ing!(639, "vodka", [], ["vodka"]),
    ing!(640, "ginebra", [], ["ginebra", "gin"]),
    ing!(641, "mirin", [], ["mirin"]),
    ing!(642, "sake", [], ["sake"]),
    ing!(
        643,
        "zumo-naranja",
        [],
        ["zumo de naranja", "suc de taronja", "orange juice"]
    ),
    ing!(
        644,
        "zumo-limon",
        [],
        ["zumo de limon", "suc de llimona", "lemon juice"]
    ),
    ing!(
        645,
        "zumo-manzana",
        [],
        ["zumo de manzana", "suc de poma", "apple juice"]
    ),
    ing!(646, "cafe", [], ["cafe", "coffee"]),
    ing!(647, "te", [], ["te", "tea"]),
    ing!(648, "matcha", [], ["matcha"]),
    ing!(
        649,
        "caldo-pollo",
        [Celery],
        [
            "caldo de pollo",
            "brou de pollastre",
            "chicken stock",
            "chicken broth"
        ]
    ),
    ing!(
        650,
        "caldo-verduras",
        [Celery],
        [
            "caldo de verduras",
            "brou de verdures",
            "vegetable stock",
            "vegetable broth"
        ]
    ),
    ing!(
        651,
        "caldo-pescado",
        [Fish, Celery],
        ["caldo de pescado", "brou de peix", "fish stock"]
    ),
    ing!(
        652,
        "caldo-carne",
        [Celery],
        ["caldo de carne", "brou de carn", "beef stock"]
    ),
    ing!(
        653,
        "fumet",
        [Fish],
        ["fumet", "fumet de peix", "fish fumet"]
    ),
    ing!(
        654,
        "pastilla-caldo",
        [Celery, Gluten],
        [
            "pastilla de caldo",
            "pastilla de brou",
            "stock cube",
            "bouillon cube"
        ]
    ),
    ing!(
        655,
        "coco-rallado",
        [],
        ["coco rallado", "coco ratllat", "desiccated coconut"]
    ),
    ing!(656, "agar-agar", [], ["agar agar", "agar-agar", "agar"]),
    ing!(657, "gelatina", [], ["gelatina", "gelatin"]),
    ing!(658, "alga-nori", [], ["alga nori", "nori", "nori seaweed"]),
    ing!(
        659,
        "alga-kombu",
        [],
        ["alga kombu", "kombu", "kombu seaweed"]
    ),
    ing!(660, "alga-wakame", [], ["alga wakame", "wakame"]),
    ing!(661, "espirulina", [], ["espirulina", "spirulina"]),
    ing!(
        662,
        "levadura-nutricional",
        [],
        [
            "levadura nutricional",
            "llevat nutricional",
            "nutritional yeast"
        ]
    ),
    ing!(663, "horchata", [], ["horchata", "orxata"]),
    ing!(
        664,
        "colorante",
        [],
        ["colorante", "colorant", "food coloring"]
    ),
    ing!(
        665,
        "esencia-vainilla",
        [],
        [
            "esencia de vainilla",
            "extracte de vainilla",
            "vanilla extract"
        ]
    ),
    ing!(
        666,
        "agua-azahar",
        [],
        [
            "agua de azahar",
            "aigua de flor de taronger",
            "orange blossom water"
        ]
    ),
    ing!(
        667,
        "agua-rosas",
        [],
        ["agua de rosas", "aigua de roses", "rose water"]
    ),
    ing!(
        668,
        "cremor-tartaro",
        [],
        ["cremor tartaro", "cream of tartar"]
    ),
    ing!(
        669,
        "extracto-malta",
        [Gluten],
        ["extracto de malta", "extracte de malt", "malt extract"]
    ),
    ing!(670, "sirope-maiz", [], ["sirope de maiz", "corn syrup"]),
    ing!(
        671,
        "pasta-curry",
        [],
        ["pasta de curry", "pasta de curri", "curry paste"]
    ),
    ing!(672, "sriracha", [], ["sriracha", "salsa sriracha"]),
    ing!(673, "harissa", [], ["harissa"]),
    ing!(674, "ras-el-hanout", [], ["ras el hanout"]),
    ing!(
        675,
        "crema-pastelera",
        [Milk, Eggs],
        ["crema pastelera", "crema pastissera", "custard"]
    ),
    ing!(
        676,
        "masa-filo",
        [Gluten],
        ["masa filo", "pasta filo", "filo dough", "phyllo"]
    ),
    ing!(677, "goma-xantana", [], ["goma xantana", "xanthan gum"]),
    ing!(
        678,
        "lecitina-soja",
        [Soy],
        ["lecitina de soja", "soy lecithin"]
    ),
    ing!(
        679,
        "sal-apio",
        [Celery],
        ["sal de apio", "sal d'api", "celery salt"]
    ),
    ing!(
        680,
        "aceite-nuez",
        [Nuts],
        ["aceite de nuez", "oli de nou", "walnut oil"]
    ),
    ing!(
        681,
        "aceite-aguacate",
        [],
        ["aceite de aguacate", "oli d'alvocat", "avocado oil"]
    ),
    ing!(
        682,
        "aceite-uva",
        [],
        [
            "aceite de pepita de uva",
            "oli de llavor de raim",
            "grape seed oil"
        ]
    ),
    ing!(
        683,
        "manteca-cacao",
        [],
        ["manteca de cacao", "mantega de cacau", "cocoa butter"]
    ),
    ing!(684, "eritritol", [], ["eritritol", "erythritol"]),
    ing!(
        685,
        "pimienta-jamaica",
        [],
        ["pimienta de jamaica", "pebre de jamaica", "allspice"]
    ),
    ing!(
        686,
        "salsa-hoisin",
        [Soy, Gluten],
        ["salsa hoisin", "hoisin sauce"]
    ),
    ing!(
        687,
        "pasta-tamarindo",
        [],
        ["pasta de tamarindo", "salsa de tamarindo", "tamarind paste"]
    ),
    ing!(688, "chutney", [], ["chutney"]),
    ing!(
        689,
        "levadura-cerveza",
        [],
        ["levadura de cerveza", "llevat de cervesa", "brewer's yeast"]
    ),
    ing!(
        690,
        "azucar-coco",
        [],
        ["azucar de coco", "sucre de coco", "coconut sugar"]
    ),
    ing!(
        691,
        "sirope-datil",
        [],
        ["sirope de datil", "xarop de datil", "date syrup"]
    ),
    ing!(
        692,
        "sesamo-negro",
        [Sesame],
        ["sesamo negro", "llavors de sesam negre", "black sesame"]
    ),
    ing!(
        693,
        "vinagre-modena",
        [Sulphites],
        ["vinagre de modena", "modena vinegar"]
    ),
];
