use crate::{
    ConfigRegistry, ManagedAppId, ManagedAppSet, ManagedConfigDocument, UiField, UiFieldKind,
};

pub fn render_settings_index(
    registry: &ConfigRegistry,
    managed: &ManagedAppSet,
    documents: &[ManagedConfigDocument],
) -> String {
    let rows = registry
        .apps()
        .into_iter()
        .map(|app| {
            let state = if managed.contains(app) {
                "managed"
            } else {
                "local"
            };
            let revision = documents
                .iter()
                .find(|document| document.app == app)
                .map(|document| document.revision.to_string())
                .unwrap_or_else(|| "-".to_string());
            format!(
                "<li><a href=\"/settings/{app}\">{}</a> <code>{state}</code> <span>revision {revision}</span></li>",
                escape_html(app.display_name())
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Loom Settings</title></head><body><h1>Loom Settings</h1><ul>{rows}</ul></body></html>"
    )
}

pub fn render_app_settings_page(
    registry: &ConfigRegistry,
    app: ManagedAppId,
    document: &ManagedConfigDocument,
) -> String {
    let Some(adapter) = registry.get(app) else {
        return "<!doctype html><html><body><h1>Unknown app</h1></body></html>".to_string();
    };
    let sections = adapter
        .ui_sections(&document.config)
        .into_iter()
        .map(|section| {
            let fields = section
                .fields
                .into_iter()
                .map(|field| render_field(&field))
                .collect::<Vec<_>>()
                .join("\n");
            format!(
                "<section><h2>{}</h2>{fields}</section>",
                escape_html(&section.title)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>{display} Settings</title></head>
<body>
<h1>{display} Settings</h1>
<form id="config-form" data-endpoint="/v1/configuration/apps/{app}" data-config="{config}">
<input type="hidden" name="expected_revision" value="{revision}">
{sections}
<button type="submit">Save</button>
</form>
<pre id="message" aria-live="polite"></pre>
<script>{script}</script>
</body>
</html>"#,
        display = escape_html(adapter.display_name()),
        revision = document.revision,
        config = escape_html(&document.config.to_string()),
        script = include_str!("settings-form.js"),
        sections = sections,
        app = app,
    )
}

fn render_field(field: &UiField) -> String {
    let value = field
        .value
        .as_ref()
        .map(field_value_to_string)
        .unwrap_or_default();
    match &field.kind {
        UiFieldKind::Boolean => {
            let checked = if field
                .value
                .as_ref()
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            {
                " checked"
            } else {
                ""
            };
            format!(
                "<label>{}<input type=\"checkbox\" data-config-path=\"{}\"{}></label>",
                escape_html(&field.label),
                escape_html(&field.path),
                checked
            )
        }
        UiFieldKind::Select => {
            let options = field
                .options
                .iter()
                .map(|option| {
                    let selected = if option.value == value {
                        " selected"
                    } else {
                        ""
                    };
                    format!(
                        "<option value=\"{}\"{}>{}</option>",
                        escape_html(&option.value),
                        selected,
                        escape_html(&option.label)
                    )
                })
                .collect::<Vec<_>>()
                .join("");
            format!(
                "<label>{}<select data-config-path=\"{}\">{options}</select></label>",
                escape_html(&field.label),
                escape_html(&field.path)
            )
        }
        UiFieldKind::Text | UiFieldKind::Number => format!(
            "<label>{}<input data-config-path=\"{}\" value=\"{}\"></label>",
            escape_html(&field.label),
            escape_html(&field.path),
            escape_html(&value)
        ),
    }
}

fn field_value_to_string(value: &serde_json::Value) -> String {
    if value.is_null() {
        return String::new();
    }
    value
        .as_str()
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| value.to_string())
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{built_in_registry, ManagedConfigDocument};

    #[test]
    fn settings_index_links_managed_apps() {
        let registry = built_in_registry();
        let managed = ManagedAppSet::parse("tea,hook");
        let tea = registry.get(ManagedAppId::Tea).unwrap();
        let mut document = ManagedConfigDocument::new(
            ManagedAppId::Tea,
            tea.schema_version(),
            tea.default_config(),
        );
        document.revision = 7;
        let html = render_settings_index(&registry, &managed, &[document]);
        assert!(html.contains("Loom Settings"));
        assert!(html.contains(
            "href=\"/settings/tea\">Tea</a> <code>managed</code> <span>revision 7</span>"
        ));
        assert!(html.contains(
            "href=\"/settings/hook\">Otter</a> <code>managed</code> <span>revision -</span>"
        ));
        assert!(html.contains(
            "href=\"/settings/talk\">Talk</a> <code>local</code> <span>revision -</span>"
        ));
    }

    #[test]
    fn app_settings_page_renders_fields_and_revision() {
        let registry = built_in_registry();
        let adapter = registry.get(ManagedAppId::Tea).expect("Tea adapter");
        let mut document = ManagedConfigDocument::new(
            ManagedAppId::Tea,
            adapter.schema_version(),
            adapter.default_config(),
        );
        document.revision = 7;
        let html = render_app_settings_page(&registry, ManagedAppId::Tea, &document);
        assert!(html.contains("Tea Settings"));
        assert!(html.contains("name=\"expected_revision\" value=\"7\""));
        assert!(html.contains("data-config-path=\"human_ticket_default_approval_policy\""));
    }
}
