//! schema.org microdata extraction, the fallback when no JSON-LD Recipe exists.
//!
//! Only properties that belong to the Recipe item are read: a property nested
//! inside another `itemscope` (say a `Person` author) is resolved through that
//! nested item's own `itemprop="name"`, never by leaking its fields upward.

use scraper::{ElementRef, Html, Selector};

use super::RawRecipe;

/// Extracts the first schema.org Recipe marked up as microdata.
pub(crate) fn extract_from_html(html: &str) -> Option<RawRecipe> {
    let document = Html::parse_document(html);
    let itemtypes = Selector::parse("[itemtype]").ok()?;
    let scope = document
        .select(&itemtypes)
        .find(|element| is_recipe_itemtype(element.value().attr("itemtype").unwrap_or("")))?;
    Some(build(scope))
}

/// Matches `schema.org/Recipe` inside a whitespace-separated `itemtype` list.
fn is_recipe_itemtype(raw: &str) -> bool {
    raw.split_whitespace().any(|token| {
        token
            .rsplit('/')
            .next()
            .is_some_and(|last| last.eq_ignore_ascii_case("Recipe"))
    })
}

/// One `itemprop` occurrence inside the Recipe scope.
struct Property<'a> {
    name: String,
    element: ElementRef<'a>,
}

/// Fills the raw recipe from a Recipe scope element.
fn build(scope: ElementRef<'_>) -> RawRecipe {
    let properties = collect_properties(scope);
    let prop_selector = Selector::parse("[itemprop]").ok();

    RawRecipe {
        title: first_text(&properties, "name"),
        description: first_text(&properties, "description"),
        author: first_nested_text(&properties, "author", prop_selector.as_ref())
            .or_else(|| first_text(&properties, "author")),
        servings: first_text(&properties, "recipeYield"),
        prep_time: first_text(&properties, "prepTime"),
        cook_time: first_text(&properties, "cookTime"),
        total_time: first_text(&properties, "totalTime"),
        ingredients: all_texts(&properties, &["recipeIngredient", "ingredients"]),
        steps: instruction_steps(&properties, prop_selector.as_ref()),
        cuisine: first_text(&properties, "recipeCuisine"),
        category: first_text(&properties, "recipeCategory"),
        keywords: all_texts(&properties, &["keywords"]),
        image: first_link(&properties, "image"),
    }
}

/// Collects `itemprop` tokens of properties that belong to the Recipe item.
fn collect_properties(scope: ElementRef<'_>) -> Vec<Property<'_>> {
    let Ok(selector) = Selector::parse("[itemprop]") else {
        return Vec::new();
    };
    let mut properties = Vec::new();
    for element in scope.select(&selector) {
        if !belongs_to_scope(element, scope) {
            continue;
        }
        for token in element
            .value()
            .attr("itemprop")
            .unwrap_or("")
            .split_whitespace()
        {
            properties.push(Property {
                name: token.to_ascii_lowercase(),
                element,
            });
        }
    }
    properties
}

/// Whether `element` sits inside `scope` without crossing another itemscope.
fn belongs_to_scope(element: ElementRef<'_>, scope: ElementRef<'_>) -> bool {
    let mut current = element.parent();
    while let Some(node) = current {
        if node.id() == scope.id() {
            return true;
        }
        let nested_item =
            ElementRef::wrap(node).is_some_and(|parent| parent.value().attr("itemscope").is_some());
        if nested_item {
            return false;
        }
        current = node.parent();
    }
    false
}

/// Raw property value: machine-readable attributes first, then text.
fn text_value(element: ElementRef<'_>) -> String {
    let value = element.value();
    if let Some(content) = value.attr("content") {
        return content.to_owned();
    }
    if let Some(datetime) = value.attr("datetime") {
        return datetime.to_owned();
    }
    element.text().collect::<Vec<_>>().join(" ")
}

/// Link-ish property value (`img[src]`, `a[href]`, `meta[content]`).
fn link_value(element: ElementRef<'_>) -> String {
    let value = element.value();
    if let Some(content) = value.attr("content") {
        return content.to_owned();
    }
    if let Some(src) = value.attr("src") {
        return src.to_owned();
    }
    if let Some(href) = value.attr("href") {
        return href.to_owned();
    }
    element.text().collect::<Vec<_>>().join(" ")
}

/// First non-empty text value among properties named `name`.
fn first_text(properties: &[Property<'_>], name: &str) -> Option<String> {
    properties
        .iter()
        .filter(|property| property.name.eq_ignore_ascii_case(name))
        .map(|property| text_value(property.element))
        .find(|value| !value.trim().is_empty())
}

/// First non-empty link value among properties named `name`.
fn first_link(properties: &[Property<'_>], name: &str) -> Option<String> {
    properties
        .iter()
        .filter(|property| property.name.eq_ignore_ascii_case(name))
        .map(|property| link_value(property.element))
        .find(|value| !value.trim().is_empty())
}

/// All non-empty text values for any of `names`.
fn all_texts(properties: &[Property<'_>], names: &[&str]) -> Vec<String> {
    properties
        .iter()
        .filter(|property| {
            names
                .iter()
                .any(|name| property.name.eq_ignore_ascii_case(name))
        })
        .map(|property| text_value(property.element))
        .filter(|value| !value.trim().is_empty())
        .collect()
}

/// First `itemprop="name"` inside a nested item, for `author`-style objects.
fn first_nested_text(
    properties: &[Property<'_>],
    name: &str,
    selector: Option<&Selector>,
) -> Option<String> {
    let selector = selector?;
    properties
        .iter()
        .filter(|property| property.name.eq_ignore_ascii_case(name))
        .find_map(|property| {
            property
                .element
                .select(selector)
                .filter(|child| {
                    child
                        .value()
                        .attr("itemprop")
                        .unwrap_or("")
                        .split_whitespace()
                        .any(|token| token.eq_ignore_ascii_case("name"))
                })
                .map(text_value)
                .find(|value| !value.trim().is_empty())
        })
}

/// Instruction steps: nested `HowToStep` texts, else the element's own text.
fn instruction_steps(properties: &[Property<'_>], selector: Option<&Selector>) -> Vec<String> {
    let mut steps = Vec::new();
    for property in properties
        .iter()
        .filter(|property| property.name.eq_ignore_ascii_case("recipeInstructions"))
    {
        let nested: Vec<String> = selector.map_or_else(Vec::new, |selector| {
            property
                .element
                .select(selector)
                .filter(|child| {
                    child
                        .value()
                        .attr("itemprop")
                        .unwrap_or("")
                        .split_whitespace()
                        .any(|token| token.eq_ignore_ascii_case("text"))
                })
                .map(text_value)
                .filter(|value| !value.trim().is_empty())
                .collect()
        });
        if nested.is_empty() {
            let own = text_value(property.element);
            if !own.trim().is_empty() {
                steps.push(own);
            }
        } else {
            steps.extend(nested);
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::extract_from_html;

    const RECIPE: &str = r#"<!doctype html>
<html><body>
<div itemscope itemtype="https://schema.org/Recipe">
  <h1 itemprop="name">Crema de calabaza</h1>
  <p itemprop="description">Suave y rapida.</p>
  <div itemprop="author" itemscope itemtype="https://schema.org/Person">
    <span itemprop="name">Marta</span>
  </div>
  <meta itemprop="recipeYield" content="6 raciones">
  <time itemprop="prepTime" datetime="PT10M"></time>
  <time itemprop="cookTime" datetime="PT25M"></time>
  <ul>
    <li itemprop="recipeIngredient">1 kg de calabaza</li>
    <li itemprop="recipeIngredient">200 ml de nata</li>
  </ul>
  <ol>
    <li itemprop="recipeInstructions">Cocer la calabaza.</li>
    <li itemprop="recipeInstructions" itemscope itemtype="https://schema.org/HowToStep">
      <span itemprop="text">Triturar con la nata.</span>
    </li>
  </ol>
  <span itemprop="recipeCuisine">Mediterranea</span>
  <meta itemprop="keywords" content="calabaza, crema">
  <img itemprop="image" src="https://example.com/crema.jpg">
</div>
</body></html>"#;

    #[test]
    fn extracts_every_property() -> Result<(), Box<dyn Error>> {
        let recipe = extract_from_html(RECIPE).ok_or("microdata recipe must parse")?;
        assert_eq!(recipe.title.as_deref(), Some("Crema de calabaza"));
        assert_eq!(recipe.description.as_deref(), Some("Suave y rapida."));
        assert_eq!(recipe.author.as_deref(), Some("Marta"));
        assert_eq!(recipe.servings.as_deref(), Some("6 raciones"));
        assert_eq!(recipe.prep_time.as_deref(), Some("PT10M"));
        assert_eq!(recipe.cook_time.as_deref(), Some("PT25M"));
        assert_eq!(
            recipe.ingredients,
            ["1 kg de calabaza".to_owned(), "200 ml de nata".to_owned()]
        );
        assert_eq!(
            recipe.steps,
            [
                "Cocer la calabaza.".to_owned(),
                "Triturar con la nata.".to_owned()
            ]
        );
        assert_eq!(recipe.cuisine.as_deref(), Some("Mediterranea"));
        assert_eq!(recipe.keywords, ["calabaza, crema".to_owned()]);
        assert_eq!(
            recipe.image.as_deref(),
            Some("https://example.com/crema.jpg")
        );
        Ok(())
    }

    #[test]
    fn html_without_a_recipe_item_yields_nothing() {
        assert!(extract_from_html("<div itemscope itemtype=\"https://schema.org/Person\"><span itemprop=\"name\">Ana</span></div>").is_none());
        assert!(extract_from_html("<p>Sin datos estructurados</p>").is_none());
    }

    #[test]
    fn nested_item_properties_do_not_leak_upward() -> Result<(), Box<dyn Error>> {
        let html = r#"<div itemscope itemtype="https://schema.org/Recipe">
            <div itemprop="author" itemscope itemtype="https://schema.org/Person">
              <span itemprop="name">Ana</span>
            </div>
            <ul><li itemprop="recipeIngredient">1 huevo</li></ul>
        </div>"#;
        let recipe = extract_from_html(html).ok_or("microdata recipe must parse")?;
        // `name` inside the Person item is not the recipe title.
        assert_eq!(recipe.title, None);
        assert_eq!(recipe.author.as_deref(), Some("Ana"));
        Ok(())
    }
}
