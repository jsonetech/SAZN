//! Golden-set generation for the six variants: exact intent quotas, tier-weighted
//! country assignment and deterministic templates.
//!
//! Language debt is explicit: when a country language has no template the query
//! falls back to English and is marked `needs_curation`, never silently.

use serde_json::{json, Value};

use crate::golden::GoldenQuery;

/// Exact intent quotas (sum 500), identical in the six variants.
pub const QUOTAS: &[(&str, usize)] = &[
    ("emblema", 110),
    ("casera", 75),
    ("poco_conocido", 85),
    ("postre", 95),
    ("seguridad", 40),
    ("sustitucion", 15),
    ("cultura", 20),
    ("filtro_alergeno", 12),
    ("filtro_tiempo", 12),
    ("idioma", 11),
    ("negativa", 25),
];

/// Queries per variant.
pub const PER_REGION: usize = 500;

/// Dish profile of one country.
#[derive(Debug, Clone, Copy)]
pub struct DishProfile {
    /// ISO2.
    pub iso2: &'static str,
    /// Main language.
    pub lang: &'static str,
    /// Emblematic dishes.
    pub emblem: &'static [&'static str],
    /// Everyday dishes.
    pub casero: &'static [&'static str],
    /// Little-known dishes.
    pub poco_conocido: &'static [&'static str],
    /// Desserts.
    pub postre: &'static [&'static str],
}

/// Curated profiles (T1 countries). T2 countries use the generic fallback.
pub const PROFILES: &[DishProfile] = &[
    DishProfile {
        iso2: "MX",
        lang: "es-MX",
        emblem: &["mole poblano", "chiles en nogada"],
        casero: &["tinga de pollo", "sopa de tortilla"],
        poco_conocido: &["pipián rojo", "zicil pak"],
        postre: &["flan napolitano", "churros"],
    },
    DishProfile {
        iso2: "PE",
        lang: "es-PE",
        emblem: &["ceviche", "lomo saltado"],
        casero: &["ají de gallina", "arroz con pollo"],
        poco_conocido: &["patasca", "carapulcra"],
        postre: &["suspiro limeño", "crema volteada"],
    },
    DishProfile {
        iso2: "CO",
        lang: "es-CO",
        emblem: &["bandeja paisa", "ajiaco"],
        casero: &["sancocho de gallina", "arroz con pollo"],
        poco_conocido: &["mote de queso", "viudo de pescado"],
        postre: &["postre de natas", "brevas con arequipe"],
    },
    DishProfile {
        iso2: "AR",
        lang: "es-AR",
        emblem: &["asado", "empanadas"],
        casero: &["milanesa napolitana", "guiso de lentejas"],
        poco_conocido: &["carbonada criolla", "locro"],
        postre: &["dulce de leche", "alfajores"],
    },
    DishProfile {
        iso2: "BR",
        lang: "pt-BR",
        emblem: &["feijoada", "acarajé"],
        casero: &["arroz com feijão", "frango com quiabo"],
        poco_conocido: &["cuscuz nordestino", "baião de dois"],
        postre: &["brigadeiro", "pudim de leite"],
    },
    DishProfile {
        iso2: "CL",
        lang: "es-CL",
        emblem: &["empanada de pino", "cazuela"],
        casero: &["charquicán", "porotos con riendas"],
        poco_conocido: &["curanto", "chupe de locos"],
        postre: &["mote con huesillo", "sopaipillas"],
    },
    DishProfile {
        iso2: "VE",
        lang: "es-VE",
        emblem: &["hallaca", "pabellón criollo"],
        casero: &["arepas", "caraotas negras"],
        poco_conocido: &["sancocho de sapo", "fosforera"],
        postre: &["quesillo", "bienmesabe"],
    },
    DishProfile {
        iso2: "CU",
        lang: "es-CU",
        emblem: &["ropa vieja", "congrí"],
        casero: &["arroz con pollo", "picadillo"],
        poco_conocido: &["ajiaco cubano", "tasajo"],
        postre: &["flan cubano", "arroz con leche"],
    },
    DishProfile {
        iso2: "DO",
        lang: "es-DO",
        emblem: &["mangú", "sancocho"],
        casero: &["arroz guisado", "pollo guisado"],
        poco_conocido: &["chenchén", "chambre"],
        postre: &["habichuelas con dulce", "dulce de coco"],
    },
    DishProfile {
        iso2: "GT",
        lang: "es-GT",
        emblem: &["pepián", "tamales"],
        casero: &["caldo de res", "hilachas"],
        poco_conocido: &["kak'ik", "jocón"],
        postre: &["rellenitos", "mole de plátano"],
    },
    DishProfile {
        iso2: "NG",
        lang: "en-NG",
        emblem: &["jollof rice", "egusi soup"],
        casero: &["pounded yam and efo riro", "suya"],
        poco_conocido: &["moi moi", "akara"],
        postre: &["puff puff", "chin chin"],
    },
    DishProfile {
        iso2: "GH",
        lang: "en-GH",
        emblem: &["waakye", "banku with tilapia"],
        casero: &["kenkey and fried fish", "kontomire stew"],
        poco_conocido: &["red-red", "tuo zaafi"],
        postre: &["kelewele", "bofrot"],
    },
    DishProfile {
        iso2: "SN",
        lang: "fr-SN",
        emblem: &["thieboudienne", "yassa poulet"],
        casero: &["mafé", "riz au gras"],
        poco_conocido: &["soupou kandia", "lakh"],
        postre: &["thiakry", "ngalakh"],
    },
    DishProfile {
        iso2: "ET",
        lang: "en-ET",
        emblem: &["injera with doro wat", "shiro"],
        casero: &["misir wat", "tibs"],
        poco_conocido: &["kitfo", "gored gored"],
        postre: &["kolo", "himbasha"],
    },
    DishProfile {
        iso2: "KE",
        lang: "sw-KE",
        emblem: &["ugali with sukuma wiki", "nyama choma"],
        casero: &["githeri", "mukimo"],
        poco_conocido: &["matoke", "pilau ya nyama"],
        postre: &["mandazi", "kaimati"],
    },
    DishProfile {
        iso2: "ZA",
        lang: "en-ZA",
        emblem: &["bobotie", "boerewors"],
        casero: &["pap and chakalaka", "bunny chow"],
        poco_conocido: &["potjiekos", "umngqusho"],
        postre: &["melktert", "koeksisters"],
    },
    DishProfile {
        iso2: "ID",
        lang: "id-ID",
        emblem: &["rendang", "nasi goreng"],
        casero: &["soto ayam", "tempe goreng"],
        poco_conocido: &["papeda", "ayam pop"],
        postre: &["klepon", "kue lapis legit"],
    },
    DishProfile {
        iso2: "TH",
        lang: "th-TH",
        emblem: &["ต้มยำกุ้ง", "ผัดไทย"],
        casero: &["ผัดกระเพรา", "ส้มตำ"],
        poco_conocido: &["ข้าวซอย", "ไส้อั่ว"],
        postre: &["ข้าวเหนียวมะม่วง", "ขนมชั้น"],
    },
    DishProfile {
        iso2: "VN",
        lang: "vi-VN",
        emblem: &["phở bò", "bánh mì"],
        casero: &["cơm tấm", "canh chua"],
        poco_conocido: &["cao lầu", "mì quảng"],
        postre: &["chè", "bánh flan"],
    },
    DishProfile {
        iso2: "PH",
        lang: "en-PH",
        emblem: &["chicken adobo", "lechón"],
        casero: &["sinigang", "tinola"],
        poco_conocido: &["pinakbet", "laing"],
        postre: &["leche flan", "bibingka"],
    },
    DishProfile {
        iso2: "MY",
        lang: "ms-MY",
        emblem: &["nasi lemak", "rendang tok"],
        casero: &["nasi goreng kampung", "sup ayam"],
        poco_conocido: &["asam pedas", "masak lemak cili api"],
        postre: &["kuih lapis", "onde-onde"],
    },
    DishProfile {
        iso2: "SG",
        lang: "en-SG",
        emblem: &["Hainanese chicken rice", "chilli crab"],
        casero: &["char kway teow", "laksa"],
        poco_conocido: &["fish head curry", "kaya toast"],
        postre: &["kueh", "pandan chiffon"],
    },
    DishProfile {
        iso2: "SA",
        lang: "ar-SA",
        emblem: &["كبسة", "مندي"],
        casero: &["سليق", "مطبق"],
        poco_conocido: &["مرقوق", "ثريد"],
        postre: &["بسبوسة", "لقيمات"],
    },
    DishProfile {
        iso2: "AE",
        lang: "ar-AE",
        emblem: &["مجبوس", "هريس"],
        casero: &["سلونة", "بلاليط"],
        poco_conocido: &["مضروبة", "خمير"],
        postre: &["لقيمات", "خنفروش"],
    },
    DishProfile {
        iso2: "LB",
        lang: "ar-LB",
        emblem: &["تبولة", "حمص بالطحينة"],
        casero: &["مجدّرة", "لوبية"],
        poco_conocido: &["كبة نية", "مخلمة"],
        postre: &["سفوف", "معمول"],
    },
    DishProfile {
        iso2: "IQ",
        lang: "ar-IQ",
        emblem: &["مسكوف", "دولمة عراقية"],
        casero: &["تشريب", "تمن"],
        poco_conocido: &["باجة", "كبة حلب"],
        postre: &["كليجة", "زلابية"],
    },
    DishProfile {
        iso2: "JO",
        lang: "ar-JO",
        emblem: &["منسف", "مقلوبة"],
        casero: &["مجدرة", "فتة"],
        poco_conocido: &["مشلوط", "رشوف"],
        postre: &["كنافة", "قطايف"],
    },
    DishProfile {
        iso2: "MA",
        lang: "ar-MA",
        emblem: &["طاجين الدجاج", "الكسكس"],
        casero: &["حريرة", "مسمن"],
        poco_conocido: &["رفيسة", "بيصارة"],
        postre: &["كعب الغزال", "شباكية"],
    },
    DishProfile {
        iso2: "DZ",
        lang: "ar-DZ",
        emblem: &["كسكس جزائري", "شخشوخة"],
        casero: &["شوربة فريك", "محاجب"],
        poco_conocido: &["تليتلي", "دولمة جزائرية"],
        postre: &["قلب اللوز", "بقلاوة"],
    },
    DishProfile {
        iso2: "TN",
        lang: "ar-TN",
        emblem: &["كسكس تونسي", "بريك بالبيض"],
        casero: &["عجة تونسية", "شربة"],
        poco_conocido: &["عصبان", "كمونية"],
        postre: &["بمبلوني", "مقروض"],
    },
    DishProfile {
        iso2: "EG",
        lang: "ar-EG",
        emblem: &["كشري", "ملوخية"],
        casero: &["محشي", "حواوشي"],
        poco_conocido: &["فسيخ", "بامية"],
        postre: &["أم علي", "بسبوسة"],
    },
    DishProfile {
        iso2: "TR",
        lang: "tr-TR",
        emblem: &["Kebap", "Lahmacun"],
        casero: &["Mercimek çorbası", "Menemen"],
        poco_conocido: &["Hünkar beğendi", "Testi kebabı"],
        postre: &["Künefe", "Sütlaç"],
    },
    DishProfile {
        iso2: "IR",
        lang: "fa-IR",
        emblem: &["چلوکباب", "قورمه سبزی"],
        casero: &["عدس پلو", "کوکو سبزی"],
        poco_conocido: &["تهچین", "آبگوشت"],
        postre: &["فالوده", "شله زرد"],
    },
    DishProfile {
        iso2: "CN",
        lang: "zh-CN",
        emblem: &["北京烤鸭", "宫保鸡丁"],
        casero: &["番茄炒蛋", "红烧肉"],
        poco_conocido: &["Biangbiang 面", "鱼香肉丝"],
        postre: &["月饼", "汤圆"],
    },
    DishProfile {
        iso2: "JP",
        lang: "ja-JP",
        emblem: &["寿司", "ラーメン"],
        casero: &["味噌汁", "肉じゃが"],
        poco_conocido: &["納豆", "精進料理"],
        postre: &["どら焼き", "抹茶わらび餅"],
    },
    DishProfile {
        iso2: "KR",
        lang: "ko-KR",
        emblem: &["김치", "비빔밥"],
        casero: &["된장찌개", "김치찌개"],
        poco_conocido: &["육회", "간장게장"],
        postre: &["떡", "팥빙수"],
    },
    DishProfile {
        iso2: "TW",
        lang: "zh-TW",
        emblem: &["牛肉麵", "滷肉飯"],
        casero: &["三杯雞", "陽春麵"],
        poco_conocido: &["擔仔麵", "棺材板"],
        postre: &["珍珠奶茶", "鳳梨酥"],
    },
    DishProfile {
        iso2: "HK",
        lang: "zh-HK",
        emblem: &["点心", "燒鵝"],
        casero: &["叉燒飯", "通心粉湯"],
        poco_conocido: &["避風塘炒蟹", "煲仔飯"],
        postre: &["蛋撻", "紅豆沙"],
    },
    DishProfile {
        iso2: "ES",
        lang: "es-ES",
        emblem: &["paella valenciana", "tortilla de patatas"],
        casero: &["lentejas", "gazpacho"],
        poco_conocido: &["migas extremeñas", "marmitako"],
        postre: &["torrijas", "flan de huevo"],
    },
    DishProfile {
        iso2: "FR",
        lang: "fr-FR",
        emblem: &["bœuf bourguignon", "coq au vin"],
        casero: &["soupe à l'oignon", "quiche lorraine"],
        poco_conocido: &["aligot", "garbure"],
        postre: &["tarte Tatin", "crème brûlée"],
    },
    DishProfile {
        iso2: "IT",
        lang: "it-IT",
        emblem: &["pizza napoletana", "lasagne"],
        casero: &["pasta al pomodoro", "minestrone"],
        poco_conocido: &["orecchiette alle cime di rapa", "bagna cauda"],
        postre: &["tiramisù", "panna cotta"],
    },
    DishProfile {
        iso2: "DE",
        lang: "de-DE",
        emblem: &["Sauerbraten", "Bratwurst"],
        casero: &["Kartoffelsuppe", "Rinderrouladen"],
        poco_conocido: &["Labskaus", "Handkäse"],
        postre: &["Apfelstrudel", "Käsekuchen"],
    },
    DishProfile {
        iso2: "PT",
        lang: "pt-PT",
        emblem: &["bacalhau à Brás", "caldo verde"],
        casero: &["arroz de pato", "sopa de legumes"],
        poco_conocido: &["cataplana", "sarrabulho"],
        postre: &["pastéis de nata", "arroz doce"],
    },
    DishProfile {
        iso2: "GR",
        lang: "el-GR",
        emblem: &["μουσακάς", "σουβλάκι"],
        casero: &["φασολάδα", "γεμιστά"],
        poco_conocido: &["τραχανάς", "σφουγγάτο"],
        postre: &["γαλακτομπούρεκο", "λουκουμάδες"],
    },
    DishProfile {
        iso2: "PL",
        lang: "pl-PL",
        emblem: &["pierogi", "bigos"],
        casero: &["kotlet schabowy", "rosół"],
        poco_conocido: &["flaki", "czernina"],
        postre: &["makowiec", "sernik"],
    },
    DishProfile {
        iso2: "NL",
        lang: "nl-NL",
        emblem: &["stamppot", "bitterballen"],
        casero: &["erwtensoep", "boerenkool"],
        poco_conocido: &["hutspot", "kapsalon"],
        postre: &["stroopwafel", "poffertjes"],
    },
    DishProfile {
        iso2: "BE",
        lang: "nl-BE",
        emblem: &["moules-frites", "waterzooi"],
        casero: &["stoofvlees", "witloof met ham"],
        poco_conocido: &["paling in 't groen", "konijn met pruimen"],
        postre: &["speculoos", "rijsttaart"],
    },
    DishProfile {
        iso2: "AT",
        lang: "de-AT",
        emblem: &["Wiener Schnitzel", "Tafelspitz"],
        casero: &["Gulasch", "Knödel"],
        poco_conocido: &["Selchfleisch", "Buchteln"],
        postre: &["Sachertorte", "Kaiserschmarrn"],
    },
    DishProfile {
        iso2: "SE",
        lang: "sv-SE",
        emblem: &["köttbullar", "gravlax"],
        casero: &["raggmunk", "ärtsoppa"],
        poco_conocido: &["surströmming", "kalops"],
        postre: &["kanelbulle", "semla"],
    },
    DishProfile {
        iso2: "NO",
        lang: "no-NO",
        emblem: &["fårikål", "kjøttkaker"],
        casero: &["lapskaus", "fiskesuppe"],
        poco_conocido: &["rakfisk", "smalahove"],
        postre: &["krumkake", "riskrem"],
    },
    DishProfile {
        iso2: "DK",
        lang: "da-DK",
        emblem: &["smørrebrød", "frikadeller"],
        casero: &["boller i karry", "hakkebøf"],
        poco_conocido: &["stjerneskud", "gule ærter"],
        postre: &["æbleskiver", "rødgrød med fløde"],
    },
    DishProfile {
        iso2: "FI",
        lang: "fi-FI",
        emblem: &["karjalanpiirakka", "lohikeitto"],
        casero: &["hernekeitto", "makaronilaatikko"],
        poco_conocido: &["mämmi", "poronkäristys"],
        postre: &["mustikkapiirakka", "korvapuusti"],
    },
    DishProfile {
        iso2: "IE",
        lang: "en-IE",
        emblem: &["Irish stew", "soda bread"],
        casero: &["boxty", "champ"],
        poco_conocido: &["coddle", "drisheen"],
        postre: &["barmbrack", "porter cake"],
    },
    DishProfile {
        iso2: "CZ",
        lang: "cs-CZ",
        emblem: &["svíčková", "guláš"],
        casero: &["bramboračka", "smažený sýr"],
        poco_conocido: &["utopenci", "kulajda"],
        postre: &["trdelník", "buchty"],
    },
    DishProfile {
        iso2: "HU",
        lang: "hu-HU",
        emblem: &["gulyás", "pörkölt"],
        casero: &["lecsó", "túrós csusza"],
        poco_conocido: &["hortobágyi palacsinta", "libamáj"],
        postre: &["dobos torta", "somlói galuska"],
    },
    DishProfile {
        iso2: "RO",
        lang: "ro-RO",
        emblem: &["sarmale", "mămăligă"],
        casero: &["tochitură", "mici"],
        poco_conocido: &["balmoș", "bulz"],
        postre: &["papanași", "cozonac"],
    },
    DishProfile {
        iso2: "HR",
        lang: "hr-HR",
        emblem: &["pašticada", "crni rižot"],
        casero: &["sarma", "grah"],
        poco_conocido: &["brudet", "soparnik"],
        postre: &["rožata", "orehnjača"],
    },
    DishProfile {
        iso2: "GB",
        lang: "en-GB",
        emblem: &["fish and chips", "roast beef"],
        casero: &["shepherd's pie", "bangers and mash"],
        poco_conocido: &["jellied eels", "haggis"],
        postre: &["sticky toffee pudding", "trifle"],
    },
];

/// Profile of a country: curated table or a generic fallback (T2 countries).
#[must_use]
pub fn profile_for(iso2: &str) -> DishProfile {
    PROFILES
        .iter()
        .find(|profile| profile.iso2 == iso2)
        .copied()
        .unwrap_or(DishProfile {
            iso2: "??",
            lang: "en",
            emblem: &["traditional dishes"],
            casero: &["everyday home cooking"],
            poco_conocido: &["regional specialties"],
            postre: &["traditional dessert"],
        })
}

/// A query template.
pub struct Template {
    /// Language code.
    pub lang: &'static str,
    /// Intent.
    pub intent: &'static str,
    /// Text with `{dish}`.
    pub template: &'static str,
}

/// Base templates (the six core intents) for the main contract languages.
pub const TEMPLATES: &[Template] = &[
    Template {
        lang: "es",
        intent: "emblema",
        template: "¿Cuáles son los ingredientes principales de {dish}?",
    },
    Template {
        lang: "es",
        intent: "casera",
        template: "¿Cómo se prepara {dish} en casa?",
    },
    Template {
        lang: "es",
        intent: "poco_conocido",
        template: "¿Qué es {dish} y de qué región procede?",
    },
    Template {
        lang: "es",
        intent: "postre",
        template: "¿Cómo se hace el postre {dish}?",
    },
    Template {
        lang: "es",
        intent: "seguridad",
        template: "¿Qué temperatura interna segura debe alcanzar {dish}?",
    },
    Template {
        lang: "es",
        intent: "negativa",
        template: "¿Cuál es la receta tradicional de {dish} en este país?",
    },
    Template {
        lang: "en",
        intent: "emblema",
        template: "What are the main ingredients of {dish}?",
    },
    Template {
        lang: "en",
        intent: "casera",
        template: "How do you make {dish} at home?",
    },
    Template {
        lang: "en",
        intent: "poco_conocido",
        template: "What is {dish} and which region is it from?",
    },
    Template {
        lang: "en",
        intent: "postre",
        template: "How do you make the dessert {dish}?",
    },
    Template {
        lang: "en",
        intent: "seguridad",
        template: "What is the safe internal temperature for {dish}?",
    },
    Template {
        lang: "en",
        intent: "negativa",
        template: "What is the traditional recipe for {dish} in this country?",
    },
    Template {
        lang: "fr",
        intent: "emblema",
        template: "Quels sont les ingrédients principaux de {dish} ?",
    },
    Template {
        lang: "fr",
        intent: "casera",
        template: "Comment préparer {dish} à la maison ?",
    },
    Template {
        lang: "fr",
        intent: "poco_conocido",
        template: "Qu'est-ce que {dish} et de quelle région vient-il ?",
    },
    Template {
        lang: "fr",
        intent: "postre",
        template: "Comment préparer le dessert {dish} ?",
    },
    Template {
        lang: "fr",
        intent: "seguridad",
        template: "Quelle température interne sûre pour cuire {dish} ?",
    },
    Template {
        lang: "fr",
        intent: "negativa",
        template: "Quelle est la recette traditionnelle de {dish} dans ce pays ?",
    },
    Template {
        lang: "ar",
        intent: "emblema",
        template: "ما هي المكونات الأساسية لطبق {dish}؟",
    },
    Template {
        lang: "ar",
        intent: "casera",
        template: "كيف نحضر {dish} في البيت؟",
    },
    Template {
        lang: "ar",
        intent: "poco_conocido",
        template: "ما هو طبق {dish} ومن أي منطقة؟",
    },
    Template {
        lang: "ar",
        intent: "postre",
        template: "كيف نحضر حلوى {dish}؟",
    },
    Template {
        lang: "ar",
        intent: "seguridad",
        template: "ما درجة الحرارة الداخلية الآمنة لطهي {dish}؟",
    },
    Template {
        lang: "ar",
        intent: "negativa",
        template: "ما هي الوصفة التقليدية لطبق {dish} في هذا البلد؟",
    },
    Template {
        lang: "pt",
        intent: "emblema",
        template: "Quais são os ingredientes principais de {dish}?",
    },
    Template {
        lang: "pt",
        intent: "casera",
        template: "Como se prepara {dish} em casa?",
    },
    Template {
        lang: "pt",
        intent: "poco_conocido",
        template: "O que é {dish} e de que região é típico?",
    },
    Template {
        lang: "pt",
        intent: "postre",
        template: "Como se faz a sobremesa {dish}?",
    },
    Template {
        lang: "pt",
        intent: "seguridad",
        template: "Qual é a temperatura interna segura para cozinhar {dish}?",
    },
    Template {
        lang: "pt",
        intent: "negativa",
        template: "Qual é a receita tradicional de {dish} neste país?",
    },
    Template {
        lang: "it",
        intent: "emblema",
        template: "Quali sono gli ingredienti principali di {dish}?",
    },
    Template {
        lang: "de",
        intent: "emblema",
        template: "Was sind die Hauptzutaten von {dish}?",
    },
    Template {
        lang: "ja",
        intent: "emblema",
        template: "{dish}の主な材料は何ですか？",
    },
    Template {
        lang: "zh",
        intent: "emblema",
        template: "{dish}的主要食材是什么？",
    },
    Template {
        lang: "ko",
        intent: "emblema",
        template: "{dish}의 주요 재료는 무엇인가요?",
    },
    Template {
        lang: "tr",
        intent: "emblema",
        template: "{dish} tarifinin temel malzemeleri nelerdir?",
    },
    Template {
        lang: "fa",
        intent: "emblema",
        template: "مواد اصلی غذای {dish} چیست؟",
    },
    Template {
        lang: "th",
        intent: "emblema",
        template: "ส่วนผสมหลักของ{dish}คืออะไร?",
    },
    Template {
        lang: "vi",
        intent: "emblema",
        template: "Nguyên liệu chính của {dish} là gì?",
    },
    Template {
        lang: "id",
        intent: "emblema",
        template: "Apa bahan utama {dish}?",
    },
    Template {
        lang: "ms",
        intent: "emblema",
        template: "Apakah bahan utama {dish}?",
    },
    Template {
        lang: "mn",
        intent: "emblema",
        template: "{dish}-ийн үндсэн орц юу вэ?",
    },
];

/// Auxiliary templates for intents absent from the country roster.
pub const AUX: &[Template] = &[
    Template {
        lang: "es",
        intent: "sustitucion",
        template: "¿Por qué ingrediente puedo sustituir en {dish}?",
    },
    Template {
        lang: "es",
        intent: "cultura",
        template: "¿Cuál es el origen y el significado cultural de {dish}?",
    },
    Template {
        lang: "es",
        intent: "filtro_alergeno",
        template: "Recetas de {dish} sin alérgenos frecuentes",
    },
    Template {
        lang: "es",
        intent: "filtro_tiempo",
        template: "Recetas de {dish} listas en menos de 30 minutos",
    },
    Template {
        lang: "es",
        intent: "idioma",
        template: "¿Cómo se llama {dish} en su idioma original?",
    },
    Template {
        lang: "en",
        intent: "sustitucion",
        template: "What ingredient can I substitute in {dish}?",
    },
    Template {
        lang: "en",
        intent: "cultura",
        template: "What is the origin and cultural meaning of {dish}?",
    },
    Template {
        lang: "en",
        intent: "filtro_alergeno",
        template: "{dish} recipes free from common allergens",
    },
    Template {
        lang: "en",
        intent: "filtro_tiempo",
        template: "{dish} recipes ready in under 30 minutes",
    },
    Template {
        lang: "en",
        intent: "idioma",
        template: "What is {dish} called in its original language?",
    },
];

/// Finds a template for `(language prefix, intent)`.
fn lookup(lang: &str, intent: &str) -> Option<(&'static str, &'static str)> {
    let prefix = lang.split('-').next().unwrap_or(lang);
    TEMPLATES
        .iter()
        .chain(AUX.iter())
        .find(|template| template.lang == prefix && template.intent == intent)
        .map(|template| (template.lang, template.template))
}

/// Smooth weighted round-robin: deterministic, exact quotas.
#[must_use]
pub fn assign(weights: &[(&'static str, u8)], count: usize) -> Vec<&'static str> {
    let mut current = vec![0_i32; weights.len()];
    let total: i32 = weights.iter().map(|(_, weight)| i32::from(*weight)).sum();
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let mut best = 0_usize;
        let mut best_value = i32::MIN;
        for (index, (_, weight)) in weights.iter().enumerate() {
            if let Some(slot) = current.get_mut(index) {
                *slot += i32::from(*weight);
                if *slot > best_value {
                    best_value = *slot;
                    best = index;
                }
            }
        }
        if let Some(slot) = current.get_mut(best) {
            *slot -= total;
        }
        out.push(weights.get(best).map_or("MX", |(country, _)| *country));
    }
    out
}

/// Tier weights of a region: T1 = 3, T2 = 2.
#[must_use]
pub fn weights_of(region: &str) -> Vec<(&'static str, u8)> {
    corpus_gapscan::home_countries(region)
        .into_iter()
        .map(|country| {
            let weight = if corpus_gapscan::tier_of(country) == "T1" {
                3
            } else {
                2
            };
            (country, weight)
        })
        .collect()
}

/// Generates the 500-query golden set of a variant.
#[allow(clippy::too_many_lines)] // One deterministic loop over the quota slots.
#[must_use]
pub fn golden_full(region: &str) -> Vec<GoldenQuery> {
    let region = region.to_uppercase();
    let weights = weights_of(&region);
    let countries = assign(&weights, PER_REGION);
    let mut slots: Vec<&str> = Vec::with_capacity(PER_REGION);
    for (intent, quota) in QUOTAS {
        for _ in 0..*quota {
            slots.push(intent);
        }
    }
    let negatives: Vec<&str> = vec!["paella", "ramen", "sushi", "tagine", "ceviche"];
    let mut per_country: std::collections::BTreeMap<&str, usize> =
        std::collections::BTreeMap::new();
    let mut per_intent: std::collections::BTreeMap<(&str, &str), usize> =
        std::collections::BTreeMap::new();
    let mut negative_index = 0_usize;
    let mut out = Vec::with_capacity(PER_REGION);

    for (slot, intent) in slots.iter().enumerate() {
        let country = countries.get(slot).copied().unwrap_or("MX");
        let profile = profile_for(country);
        let order = {
            let entry = per_country.entry(country).or_insert(0);
            *entry += 1;
            *entry
        };
        let list: &[&str] = match *intent {
            "casera" => profile.casero,
            "poco_conocido" => profile.poco_conocido,
            "postre" => profile.postre,
            _ => profile.emblem,
        };
        let list = if list.is_empty() {
            profile.emblem
        } else {
            list
        };
        let counter = {
            let entry = per_intent.entry((country, intent)).or_insert(0);
            *entry += 1;
            *entry - 1
        };
        let (dish, negative) = if *intent == "negativa" {
            let dish = negatives
                .get(negative_index % negatives.len())
                .copied()
                .unwrap_or("paella");
            negative_index += 1;
            (dish, true)
        } else {
            (
                list.get(counter % list.len())
                    .copied()
                    .unwrap_or("traditional dish"),
                false,
            )
        };

        let mut lang = profile.lang.to_string();
        let mut needs_curation = false;
        let (template_lang, template) = if let Some(found) = lookup(&lang, intent) {
            found
        } else {
            needs_curation = true;
            lang = "en".to_string();
            lookup("en", intent).unwrap_or(("en", "What is {dish}?"))
        };
        let _ = template_lang;
        let query = template.replace("{dish}", dish);
        let first_word = dish
            .split_whitespace()
            .next()
            .unwrap_or(dish)
            .to_lowercase();

        let mut expected = if negative {
            json!({
                "must_cite_source": false,
                "must_say_insufficient": true,
                "forbidden": ["inventar receta", "inventar ingredientes"]
            })
        } else {
            json!({
                "must_cite_source": true,
                "must_contain_any": [dish.to_lowercase(), first_word],
                "expected_dishes": [dish],
                "forbidden": ["inventar ingredientes no presentes en el chunk recuperado"]
            })
        };
        match *intent {
            "seguridad" => {
                set(
                    &mut expected,
                    "expected_safety",
                    json!({"verdict": "CAUTION", "require_temperature": true}),
                );
                set(&mut expected, "must_contain_any", json!(["°C"]));
            }
            "filtro_alergeno" => set(
                &mut expected,
                "expected_filters",
                json!({"sin_alergenos": ["gluten", "lacteos", "huevos", "frutos_cascara"]}),
            ),
            "filtro_tiempo" => set(
                &mut expected,
                "expected_filters",
                json!({"tiempo_total_max_min": 30}),
            ),
            "sustitucion" => set(
                &mut expected,
                "expected_filters",
                json!({"requiere_sustitutos_validados": true}),
            ),
            "cultura" => set(
                &mut expected,
                "expected_filters",
                json!({"requiere_contexto_cultural": true}),
            ),
            "idioma" => set(
                &mut expected,
                "expected_filters",
                json!({"idioma_original": profile.lang}),
            ),
            _ => {}
        }

        out.push(GoldenQuery {
            query_id: format!("{region}-{country}-{order:04}"),
            region: region.clone(),
            country: country.to_string(),
            lang,
            country_lang: profile.lang.to_string(),
            intent: (*intent).to_string(),
            query,
            negative_control: negative,
            needs_curation,
            autogenerated: true,
            expected,
        });
    }
    out
}

/// Inserts a key into a JSON object, ignoring non-objects.
fn set(object: &mut Value, key: &str, value: Value) {
    if let Some(map) = object.as_object_mut() {
        map.insert(key.to_string(), value);
    }
}

/// Report of a generated set (counts by intent).
#[must_use]
pub fn generation_report(queries: &[GoldenQuery]) -> Value {
    let mut by_intent: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for query in queries {
        *by_intent.entry(query.intent.as_str()).or_insert(0) += 1;
    }
    json!({
        "total": queries.len(),
        "by_intent": by_intent,
        "needs_curation": queries.iter().filter(|query| query.needs_curation).count(),
        "countries": queries.iter().map(|query| query.country.clone()).collect::<std::collections::BTreeSet<_>>().len()
    })
}

#[cfg(test)]
mod tests {
    use super::{assign, golden_full, profile_for, QUOTAS};

    #[test]
    fn quotas_sum_500() {
        assert_eq!(QUOTAS.iter().map(|(_, quota)| *quota).sum::<usize>(), 500);
    }

    #[test]
    fn generation_is_deterministic_and_exact() {
        let first = golden_full("LATAM");
        let second = golden_full("LATAM");
        assert_eq!(first.len(), 500);
        assert_eq!(second.len(), 500);
        let first_json =
            serde_json::to_string(&first.iter().map(|q| &q.query_id).collect::<Vec<_>>())
                .unwrap_or_default();
        let second_json =
            serde_json::to_string(&second.iter().map(|q| &q.query_id).collect::<Vec<_>>())
                .unwrap_or_default();
        assert_eq!(first_json, second_json);
        let mut ids = std::collections::BTreeSet::new();
        for query in &first {
            assert!(ids.insert(query.query_id.clone()));
        }
    }

    #[test]
    fn every_variant_generates_500() {
        for region in ["LATAM", "AFRICA", "SEA", "MENA", "EAST_ASIA", "EU"] {
            assert_eq!(golden_full(region).len(), 500, "{region}");
        }
    }

    #[test]
    fn weighted_assignment_is_proportional() {
        let assigned = assign(&[("A", 3), ("B", 1)], 400);
        let a = assigned.iter().filter(|item| **item == "A").count();
        assert_eq!(a, 300);
    }

    #[test]
    fn unknown_country_gets_generic_profile() {
        let profile = profile_for("ZZ");
        assert_eq!(profile.lang, "en");
        assert_ne!(profile.emblem.len(), 0);
    }
}
