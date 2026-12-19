//! Cereals, flours, bread, pasta, rice and leavening.

use crate::ontology::Ingredient;

pub(crate) static INGREDIENTS: &[Ingredient] = &[
    ing!(
        201,
        "harina-trigo",
        [Gluten],
        [
            "harina",
            "harina de trigo",
            "farina",
            "farina de blat",
            "flour",
            "wheat flour",
            "all-purpose flour"
        ],
        530
    ),
    ing!(
        202,
        "harina-maiz",
        [],
        [
            "harina de maiz",
            "farina de blat de moro",
            "corn flour",
            "cornmeal",
            "polenta"
        ]
    ),
    ing!(
        203,
        "harina-arroz",
        [],
        ["harina de arroz", "farina d'arros", "rice flour"]
    ),
    ing!(
        204,
        "harina-avena",
        [Gluten],
        ["harina de avena", "farina de civada", "oat flour"]
    ),
    ing!(
        205,
        "harina-centeno",
        [Gluten],
        ["harina de centeno", "farina de segol", "rye flour"]
    ),
    ing!(
        206,
        "harina-garbanzo",
        [],
        [
            "harina de garbanzo",
            "farina de cigro",
            "chickpea flour",
            "gram flour"
        ]
    ),
    ing!(
        207,
        "semola-trigo",
        [Gluten],
        [
            "semola de trigo",
            "semola",
            "semola de blat",
            "semolina",
            "durum wheat semolina"
        ]
    ),
    ing!(208, "arroz", [], ["arroz", "arros", "rice"]),
    ing!(
        209,
        "arroz-bomba",
        [],
        ["arroz bomba", "arros bomba", "bomba rice"]
    ),
    ing!(
        210,
        "arroz-basmati",
        [],
        ["arroz basmati", "arros basmati", "basmati rice"]
    ),
    ing!(
        211,
        "arroz-integral",
        [],
        ["arroz integral", "arros integral", "brown rice"]
    ),
    ing!(
        212,
        "arroz-glutinoso",
        [],
        [
            "arroz glutinoso",
            "arros glutinos",
            "glutinous rice",
            "sticky rice"
        ]
    ),
    ing!(213, "pan", [Gluten], ["pan", "pa", "bread"]),
    ing!(
        214,
        "pan-integral",
        [Gluten],
        [
            "pan integral",
            "pa integral",
            "wholemeal bread",
            "whole wheat bread"
        ]
    ),
    ing!(
        215,
        "pan-molde",
        [Gluten],
        [
            "pan de molde",
            "pa de motlle",
            "sliced bread",
            "sandwich bread"
        ]
    ),
    ing!(
        216,
        "pan-rallado",
        [Gluten],
        ["pan rallado", "pa ratllat", "breadcrumbs", "bread crumbs"]
    ),
    ing!(217, "panko", [Gluten], ["panko"]),
    ing!(
        218,
        "baguette",
        [Gluten],
        ["baguette", "barra de pan", "baguet"]
    ),
    ing!(
        219,
        "pan-pita",
        [Gluten],
        ["pan de pita", "pa de pita", "pita bread"]
    ),
    ing!(
        220,
        "pan-hamburguesa",
        [Gluten, Sesame],
        [
            "pan de hamburguesa",
            "pa d'hamburguesa",
            "burger bun",
            "hamburger bun"
        ]
    ),
    ing!(221, "pasta", [Gluten], ["pasta", "pasta seca", "dry pasta"]),
    ing!(
        222,
        "espagueti",
        [Gluten],
        ["espagueti", "espaguetis", "spaghetti"]
    ),
    ing!(
        223,
        "macarrones",
        [Gluten],
        ["macarrones", "macarrons", "macaroni"]
    ),
    ing!(224, "fideos", [Gluten], ["fideos", "fideus", "vermicelli"]),
    ing!(225, "tallarines", [Gluten], ["tallarines", "tagliatelle"]),
    ing!(226, "lasana", [Gluten], ["lasana", "lasanya", "lasagna"]),
    ing!(227, "cuscus", [Gluten], ["cuscus", "cous cous", "couscous"]),
    ing!(228, "bulgur", [Gluten], ["bulgur", "trigo bulgur"]),
    ing!(229, "quinoa", [], ["quinoa"]),
    ing!(
        230,
        "avena",
        [Gluten],
        ["avena", "civada", "oats", "oat flakes", "rolled oats"]
    ),
    ing!(231, "cebada", [Gluten], ["cebada", "ordi", "barley"]),
    ing!(232, "centeno", [Gluten], ["centeno", "segol", "rye"]),
    ing!(
        233,
        "trigo-sarraceno",
        [],
        ["trigo sarraceno", "fajol", "buckwheat"]
    ),
    ing!(234, "mijo", [], ["mijo", "mill", "millet"]),
    ing!(235, "sorgo", [], ["sorgo", "sorghum"]),
    ing!(
        236,
        "maiz-palomitas",
        [],
        [
            "maiz palomitas",
            "maiz para palomitas",
            "palomitas",
            "popcorn"
        ]
    ),
    ing!(
        237,
        "tortilla-maiz",
        [],
        ["tortilla de maiz", "tortita de maiz", "corn tortilla"]
    ),
    ing!(
        238,
        "tortilla-trigo",
        [Gluten],
        [
            "tortilla de trigo",
            "tortilla de blat",
            "flour tortilla",
            "wrap"
        ]
    ),
    ing!(
        239,
        "salvado-trigo",
        [Gluten],
        ["salvado de trigo", "sego", "wheat bran"]
    ),
    ing!(
        240,
        "germen-trigo",
        [Gluten],
        ["germen de trigo", "germen de blat", "wheat germ"]
    ),
    ing!(
        241,
        "harina-espelta",
        [Gluten],
        ["harina de espelta", "farina d'espelta", "spelt flour"]
    ),
    ing!(242, "espelta", [Gluten], ["espelta", "spelt"]),
    ing!(
        243,
        "seitan",
        [Gluten],
        ["seitan", "gluten de trigo", "wheat gluten"]
    ),
    ing!(
        244,
        "masa-hojaldre",
        [Gluten],
        ["masa de hojaldre", "massa de full", "puff pastry"]
    ),
    ing!(
        245,
        "masa-quebrada",
        [Gluten],
        [
            "masa quebrada",
            "pasta brisa",
            "massa trencada",
            "shortcrust pastry"
        ]
    ),
    ing!(
        246,
        "galleta",
        [Gluten],
        ["galleta", "galetes", "cookie", "cookies", "biscuit", "biscuits"]
    ),
    ing!(
        247,
        "pan-tostado",
        [Gluten],
        ["pan tostado", "pa torrat", "toast", "rusk"]
    ),
    ing!(248, "gofio", [Gluten], ["gofio"]),
    ing!(
        249,
        "harina-coco",
        [],
        ["harina de coco", "farina de coco", "coconut flour"]
    ),
    ing!(
        250,
        "harina-almendra",
        [Nuts],
        [
            "harina de almendra",
            "farina d'ametlla",
            "almond flour",
            "ground almonds"
        ]
    ),
    ing!(
        251,
        "harina-castana",
        [],
        ["harina de castana", "farina de castanya", "chestnut flour"]
    ),
    ing!(
        252,
        "harina-tapioca",
        [],
        [
            "harina de tapioca",
            "farina de tapioca",
            "tapioca flour",
            "tapioca starch"
        ]
    ),
    ing!(
        253,
        "almidon-maiz",
        [],
        [
            "almidon de maiz",
            "mido de blat de moro",
            "cornstarch",
            "corn starch",
            "maicena"
        ]
    ),
    ing!(
        254,
        "levadura-fresca",
        [],
        ["levadura fresca", "llevat fresc", "fresh yeast"]
    ),
    ing!(
        255,
        "levadura-seca",
        [],
        [
            "levadura seca",
            "levadura de panaderia",
            "llevat sec",
            "dry yeast",
            "active dry yeast"
        ]
    ),
    ing!(
        256,
        "levadura-quimica",
        [],
        ["levadura quimica", "llevat quimic", "baking powder"]
    ),
    ing!(
        257,
        "bicarbonato",
        [],
        [
            "bicarbonato",
            "bicarbonat de sodi",
            "baking soda",
            "bicarbonate of soda"
        ]
    ),
    ing!(
        258,
        "fideos-arroz",
        [],
        ["fideos de arroz", "fideus d'arros", "rice noodles"]
    ),
    ing!(
        259,
        "arroz-salvaje",
        [],
        ["arroz salvaje", "arros salvatge", "wild rice"]
    ),
    ing!(260, "muesli", [Gluten], ["muesli"]),
];
