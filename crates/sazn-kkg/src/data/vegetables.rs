//! Vegetables, bulbs, greens and fresh aromatics.

use crate::ontology::Ingredient;

pub(crate) static INGREDIENTS: &[Ingredient] = &[
    ing!(1, "ajo", [], ["ajo", "all", "garlic"]),
    ing!(2, "cebolla", [], ["cebolla", "ceba", "onion"]),
    ing!(
        3,
        "cebolla-morada",
        [],
        ["cebolla morada", "ceba vermella", "red onion"]
    ),
    ing!(
        4,
        "cebolleta",
        [],
        [
            "cebolleta",
            "cebolla tierna",
            "ceba tendra",
            "spring onion",
            "green onion",
            "scallion"
        ]
    ),
    ing!(
        5,
        "cebollino",
        [],
        ["cebollino", "cibulet", "chive", "chives"]
    ),
    ing!(6, "puerro", [], ["puerro", "porro", "leek"]),
    ing!(7, "chalota", [], ["chalota", "escalunya", "shallot"]),
    ing!(8, "tomate", [], ["tomate", "tomaquet", "tomato"]),
    ing!(
        9,
        "tomate-cherry",
        [],
        [
            "tomate cherry",
            "tomate cereza",
            "tomaquet cherry",
            "cherry tomato"
        ]
    ),
    ing!(
        10,
        "tomate-triturado",
        [],
        [
            "tomate triturado",
            "tomate en conserva",
            "tomaquet triturat",
            "crushed tomato",
            "chopped tomatoes"
        ]
    ),
    ing!(
        11,
        "concentrado-tomate",
        [],
        [
            "concentrado de tomate",
            "concentrat de tomaquet",
            "tomato paste",
            "tomate concentrado"
        ]
    ),
    ing!(
        12,
        "tomate-frito",
        [],
        ["tomate frito", "tomaquet fregit", "fried tomato sauce"]
    ),
    ing!(
        13,
        "salsa-tomate",
        [],
        ["salsa de tomate", "salsa de tomaquet", "tomato sauce"]
    ),
    ing!(14, "ketchup", [], ["ketchup", "quetxup"]),
    ing!(
        15,
        "pimiento-verde",
        [],
        ["pimiento verde", "pebrot verd", "green pepper"]
    ),
    ing!(
        16,
        "pimiento-rojo",
        [],
        ["pimiento rojo", "pebrot vermell", "red pepper"]
    ),
    ing!(
        17,
        "pimiento-amarillo",
        [],
        ["pimiento amarillo", "pebrot groc", "yellow pepper"]
    ),
    ing!(
        18,
        "pimiento-padron",
        [],
        [
            "pimiento del padron",
            "pimiento de padron",
            "pebrot de padro",
            "padron pepper"
        ]
    ),
    ing!(
        19,
        "pimiento-piquillo",
        [],
        [
            "pimiento de piquillo",
            "piquillo",
            "pebrot de piquillo",
            "piquillo pepper"
        ]
    ),
    ing!(
        20,
        "guindilla",
        [],
        [
            "guindilla",
            "chile",
            "chili",
            "bitxo",
            "chilli pepper",
            "chile pepper"
        ]
    ),
    ing!(21, "jalapeno", [], ["jalapeno", "jalapeno pepper"]),
    ing!(
        22,
        "berenjena",
        [],
        ["berenjena", "alberginia", "eggplant", "aubergine"]
    ),
    ing!(
        23,
        "calabacin",
        [],
        ["calabacin", "carbasso", "zucchini", "courgette"]
    ),
    ing!(
        24,
        "calabaza",
        [],
        ["calabaza", "carbassa", "pumpkin", "squash"]
    ),
    ing!(
        25,
        "calabaza-butternut",
        [],
        [
            "calabaza butternut",
            "carbassa butternut",
            "butternut squash"
        ]
    ),
    ing!(26, "pepino", [], ["pepino", "cogombre", "cucumber"]),
    ing!(
        27,
        "pepinillo",
        [],
        ["pepinillo", "cogombret", "pickle", "gherkin"]
    ),
    ing!(28, "zanahoria", [], ["zanahoria", "pastanaga", "carrot"]),
    ing!(29, "patata", [], ["patata", "creilla", "potato"]),
    ing!(
        30,
        "boniato",
        [],
        ["boniato", "moniato", "batata", "sweet potato"]
    ),
    ing!(
        31,
        "remolacha",
        [],
        ["remolacha", "remolatxa", "beetroot", "beet"]
    ),
    ing!(32, "rabano", [], ["rabano", "rave", "radish"]),
    ing!(33, "nabo", [], ["nabo", "nap", "turnip"]),
    ing!(
        34,
        "daikon",
        [],
        ["daikon", "rabano blanco", "white radish"]
    ),
    ing!(35, "apio", [Celery], ["apio", "api", "celery"]),
    ing!(
        36,
        "apionabo",
        [Celery],
        ["apionabo", "api nap", "celeriac"]
    ),
    ing!(37, "hinojo", [], ["hinojo", "fonoll", "fennel"]),
    ing!(38, "alcachofa", [], ["alcachofa", "carxofa", "artichoke"]),
    ing!(
        39,
        "esparrago-verde",
        [],
        ["esparrago verde", "esparrec verd", "green asparagus"]
    ),
    ing!(
        40,
        "esparrago-blanco",
        [],
        ["esparrago blanco", "esparrec blanc", "white asparagus"]
    ),
    ing!(
        41,
        "judia-verde",
        [],
        [
            "judia verde",
            "judias verdes",
            "mongeta tendra",
            "mongetes tendres",
            "green bean",
            "green beans",
            "haricot vert"
        ]
    ),
    ing!(42, "guisante", [], ["guisante", "pesol", "pea", "peas"]),
    ing!(43, "tirabeque", [], ["tirabeque", "tirabec", "snow pea"]),
    ing!(44, "brocoli", [], ["brocoli", "broquil", "broccoli"]),
    ing!(
        45,
        "coliflor",
        [],
        ["coliflor", "col-i-flor", "cauliflower"]
    ),
    ing!(46, "repollo", [], ["repollo", "col", "cabbage"]),
    ing!(
        47,
        "lombarda",
        [],
        ["lombarda", "col llombarda", "red cabbage"]
    ),
    ing!(
        48,
        "coles-bruselas",
        [],
        ["coles de bruselas", "cols de bruselles", "brussels sprouts"]
    ),
    ing!(
        49,
        "col-china",
        [],
        ["col china", "col xinesa", "chinese cabbage", "napa cabbage"]
    ),
    ing!(50, "kale", [], ["kale", "col kale"]),
    ing!(51, "espinaca", [], ["espinaca", "espinac", "spinach"]),
    ing!(52, "acelga", [], ["acelga", "bleda", "chard"]),
    ing!(53, "borraja", [], ["borraja", "borratja", "borage"]),
    ing!(54, "lechuga", [], ["lechuga", "enciam", "lettuce"]),
    ing!(
        55,
        "lechuga-romana",
        [],
        ["lechuga romana", "enciam roma", "romaine lettuce"]
    ),
    ing!(56, "rucula", [], ["rucula", "ruqueta", "rocket", "arugula"]),
    ing!(57, "escarola", [], ["escarola", "escarole"]),
    ing!(58, "endivia", [], ["endivia", "endive"]),
    ing!(59, "berro", [], ["berro", "creixans", "watercress"]),
    ing!(
        60,
        "maiz",
        [],
        ["maiz", "blat de moro", "corn", "sweetcorn"]
    ),
    ing!(
        61,
        "champinon",
        [],
        ["champinon", "xampinyo", "button mushroom", "mushroom"]
    ),
    ing!(62, "seta", [], ["seta", "bolet", "wild mushroom"]),
    ing!(63, "shiitake", [], ["shiitake"]),
    ing!(
        64,
        "seta-ostra",
        [],
        ["seta ostra", "girgola", "oyster mushroom"]
    ),
    ing!(65, "portobello", [], ["portobello"]),
    ing!(66, "trufa", [], ["trufa", "tofona", "truffle"]),
    ing!(
        67,
        "berza",
        [],
        ["berza", "col verda", "collard greens", "spring greens"]
    ),
    ing!(68, "grelos", [], ["grelos", "rapini", "broccoli rabe"]),
    ing!(69, "cardo", [], ["cardo", "card", "cardoon"]),
    ing!(
        70,
        "diente-leon",
        [],
        ["diente de leon", "dent de lleo", "dandelion"]
    ),
    ing!(71, "ortiga", [], ["ortiga", "nettle", "stinging nettle"]),
    ing!(
        72,
        "flor-calabacin",
        [],
        ["flor de calabacin", "flor de carbasso", "zucchini blossom"]
    ),
    ing!(73, "okra", [], ["okra", "quimbombo", "ladies fingers"]),
    ing!(74, "yuca", [], ["yuca", "mandioca", "cassava", "manioc"]),
    ing!(75, "chayote", [], ["chayote", "xaiota", "chayote squash"]),
    ing!(
        76,
        "pimiento-choricero",
        [],
        ["pimiento choricero", "pebrot xoricer", "choricero pepper"]
    ),
    ing!(77, "nora", [], ["nora", "nyora", "dried sweet pepper"]),
    ing!(
        78,
        "tomate-seco",
        [],
        [
            "tomate seco",
            "tomates secos",
            "tomaquet sec",
            "sun-dried tomato",
            "sun-dried tomatoes"
        ]
    ),
    ing!(
        79,
        "cebolla-polvo",
        [],
        ["cebolla en polvo", "ceba en pols", "onion powder"]
    ),
    ing!(
        80,
        "ajo-polvo",
        [],
        ["ajo en polvo", "all en pols", "garlic powder"]
    ),
    ing!(
        81,
        "wasabi",
        [],
        ["wasabi", "rabano picante", "horseradish"]
    ),
    ing!(
        82,
        "palmito",
        [],
        ["palmito", "palm hearts", "heart of palm"]
    ),
    ing!(
        83,
        "brote-soja",
        [Soy],
        [
            "brote de soja",
            "brots de soja",
            "bean sprouts",
            "soy sprouts"
        ]
    ),
    ing!(84, "calcot", [], ["calcot", "calcot onion"]),
    ing!(
        85,
        "calabaza-espagueti",
        [],
        [
            "calabaza espagueti",
            "carbassa espagueti",
            "spaghetti squash"
        ]
    ),
    ing!(
        86,
        "lechuga-iceberg",
        [],
        ["lechuga iceberg", "enciam iceberg", "iceberg lettuce"]
    ),
    ing!(
        87,
        "lechuga-batavia",
        [],
        ["lechuga batavia", "enciam batavia", "batavia lettuce"]
    ),
    ing!(88, "enoki", [], ["enoki", "seta enoki", "enoki mushroom"]),
    ing!(89, "shimeji", [], ["shimeji", "seta shimeji"]),
];
