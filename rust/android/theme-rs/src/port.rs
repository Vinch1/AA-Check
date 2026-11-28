//! The Rust port of `src/main/kotlin/com/aacheck/themeface/`.
//!
//! The original facade drives the verbatim `ui/theme/Theme.kt` snapshot against deterministic
//! Compose stand-ins. Every projection here mirrors those sources: the palette, typography and
//! shape tables below are `Theme.kt`'s `LightColors`/`DarkColors`/`AppTypography`/`AppShapes`,
//! and the mode resolution mirrors `AaCheckTheme`/`AaCheckAppTheme`/`ThemeController`.

#![forbid(unsafe_code)]

use serde_json::{Map, Value};

type Obj = Map<String, Value>;

fn object() -> Obj {
    Map::new()
}

fn text(value: impl Into<String>) -> Value {
    Value::String(value.into())
}

fn val(target: Obj) -> Value {
    Value::Object(target)
}

/// Gson-compatible JSON: HTML-escapes `< > & = '` in strings like `Gson.toJson` does.
fn gson(value: &Value) -> Result<String, String> {
    let mut out = serde_json::to_string(value).map_err(|e| e.to_string())?;
    for (from, to) in [
        ('<', "\\u003c"),
        ('>', "\\u003e"),
        ('&', "\\u0026"),
        ('=', "\\u003d"),
        ('\'', "\\u0027"),
    ] {
        out = out.replace(from, to);
    }
    Ok(out)
}

/// `Theme.kt` `LightColors`: every slot `lightColorScheme` receives, in declaration order.
const LIGHT_COLORS: &[(&str, u32)] = &[
    ("primary", 0xFF9C4A28),
    ("onPrimary", 0xFFFBEDE2),
    ("primaryContainer", 0xFFF4DDCD),
    ("onPrimaryContainer", 0xFF3A1606),
    ("inversePrimary", 0xFFE6B295),
    ("secondary", 0xFFB5895A),
    ("onSecondary", 0xFF2C1A08),
    ("secondaryContainer", 0xFFF2DEC4),
    ("onSecondaryContainer", 0xFF3A2810),
    ("tertiary", 0xFF7C6A4F),
    ("onTertiary", 0xFFFBF6EF),
    ("tertiaryContainer", 0xFFE7DBC4),
    ("onTertiaryContainer", 0xFF2E2516),
    ("background", 0xFFFBF5EE),
    ("onBackground", 0xFF2B2118),
    ("surface", 0xFFFDFAF5),
    ("onSurface", 0xFF2B2118),
    ("surfaceVariant", 0xFFF1E4D4),
    ("onSurfaceVariant", 0xFF6E5E4D),
    ("surfaceTint", 0xFF9C4A28),
    ("outline", 0xFFDCCBB8),
    ("outlineVariant", 0xFFEAD9C6),
    ("error", 0xFFB3261E),
    ("onError", 0xFFFCEEEE),
    ("errorContainer", 0xFFF9DEDC),
    ("onErrorContainer", 0xFF410E0B),
    ("scrim", 0xFF000000),
];

/// `Theme.kt` `DarkColors`: every slot `darkColorScheme` receives, in declaration order.
const DARK_COLORS: &[(&str, u32)] = &[
    ("primary", 0xFFE6B295),
    ("onPrimary", 0xFF4A1E0C),
    ("primaryContainer", 0xFF7A3A20),
    ("onPrimaryContainer", 0xFFFBDDCC),
    ("inversePrimary", 0xFF9C4A28),
    ("secondary", 0xFFD9B98A),
    ("onSecondary", 0xFF3A260E),
    ("secondaryContainer", 0xFF553B20),
    ("onSecondaryContainer", 0xFFF4DEC1),
    ("tertiary", 0xFFCFC0A4),
    ("onTertiary", 0xFF332B1A),
    ("tertiaryContainer", 0xFF4A4030),
    ("onTertiaryContainer", 0xFFEBE0C9),
    ("background", 0xFF1B1510),
    ("onBackground", 0xFFEDE2D6),
    ("surface", 0xFF221B15),
    ("onSurface", 0xFFEDE2D6),
    ("surfaceVariant", 0xFF3B3025),
    ("onSurfaceVariant", 0xFFCBB9A4),
    ("surfaceTint", 0xFFE6B295),
    ("outline", 0xFF54463A),
    ("outlineVariant", 0xFF3F3328),
    ("error", 0xFFF2B8B0),
    ("onError", 0xFF410E0B),
    ("errorContainer", 0xFF410E0B),
    ("onErrorContainer", 0xFFF9DEDC),
    ("scrim", 0xFF000000),
];

/// `Theme.kt` `AppTypography`: `(slot, family, weight, fontSize, lineHeight, letterSpacing)`.
/// Floats are `sp` values exactly as the source passes them through `Double.sp`/`Int.sp`.
const TYPOGRAPHY: &[(&str, &str, u16, f32, f32, f32)] = &[
    ("displayLarge", "Serif", 300, 57.0, 64.0, -0.5),
    ("displayMedium", "Serif", 400, 45.0, 52.0, 0.0),
    ("displaySmall", "Serif", 400, 36.0, 44.0, 0.0),
    ("headlineLarge", "Serif", 400, 32.0, 40.0, 0.0),
    ("headlineMedium", "Serif", 500, 28.0, 36.0, 0.0),
    ("headlineSmall", "Serif", 500, 24.0, 32.0, 0.0),
    ("titleLarge", "Serif", 500, 22.0, 28.0, 0.0),
    ("titleMedium", "Serif", 500, 16.0, 24.0, 0.15),
    ("titleSmall", "Serif", 500, 14.0, 20.0, 0.1),
    ("bodyLarge", "SansSerif", 400, 16.0, 24.0, 0.15),
    ("bodyMedium", "SansSerif", 400, 14.0, 20.0, 0.25),
    ("bodySmall", "SansSerif", 400, 12.0, 16.0, 0.4),
    ("labelLarge", "SansSerif", 500, 14.0, 20.0, 0.1),
    ("labelMedium", "SansSerif", 500, 12.0, 16.0, 0.5),
    ("labelSmall", "SansSerif", 500, 11.0, 16.0, 0.5),
];

/// `Theme.kt` `AppShapes`: `RoundedCornerShape` radii in `dp` per size slot.
const SHAPES: &[(&str, f32)] = &[
    ("extraSmall", 10.0),
    ("small", 14.0),
    ("medium", 20.0),
    ("large", 26.0),
    ("extraLarge", 32.0),
];

/// Java `Float.toString` semantics: shortest round-trip digits, but integral values keep `.0`.
fn java_float(value: f32) -> String {
    let rendered = format!("{value}");
    if rendered.contains('.') || rendered.contains('e') || rendered.contains('E') {
        rendered
    } else {
        format!("{rendered}.0")
    }
}

/// `ThemeMode.valueOf`: the three valid names, or the original's exact
/// `IllegalArgumentException` message for anything else.
fn parse_mode(raw: &str) -> Result<&'static str, String> {
    match raw {
        "SYSTEM" | "LIGHT" | "DARK" => Ok(match raw {
            "SYSTEM" => "SYSTEM",
            "LIGHT" => "LIGHT",
            _ => "DARK",
        }),
        _ => Err(format!(
            "IllegalArgumentException|No enum constant com.aacheck.app.core.ThemeMode.{raw}"
        )),
    }
}

fn field<'a>(input: &'a Obj, key: &str) -> Option<&'a Value> {
    input.get(key).filter(|value| !value.is_null())
}

fn string(input: &Obj, key: &str) -> Option<String> {
    field(input, key)
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn boolean(input: &Obj, key: &str, default: bool) -> bool {
    field(input, key)
        .and_then(Value::as_bool)
        .unwrap_or(default)
}

/// `TokenStore.themeMode` read: the stand-in seeds it from the scenario's `prefs.theme_mode`.
fn prefs_theme_mode(input: &Obj) -> Option<String> {
    input
        .get("prefs")
        .and_then(Value::as_object)
        .and_then(|prefs| prefs.get("theme_mode"))
        .filter(|value| !value.is_null())
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn colors_json(scheme: &[(&str, u32)]) -> Obj {
    let mut out = object();
    for (slot, argb) in scheme {
        out.insert((*slot).to_string(), text(format!("0x{argb:08X}")));
    }
    out
}

fn style_entry(family: &str, weight: u16, size: f32, line: f32, spacing: f32) -> Obj {
    let mut entry = object();
    entry.insert("fontFamily".to_string(), text(family));
    entry.insert("weight".to_string(), Value::from(weight));
    entry.insert("fontSize".to_string(), text(java_float(size)));
    entry.insert("lineHeight".to_string(), text(java_float(line)));
    entry.insert("letterSpacing".to_string(), text(java_float(spacing)));
    entry
}

fn typography_json() -> Obj {
    let mut out = object();
    for (slot, family, weight, size, line, spacing) in TYPOGRAPHY {
        out.insert(
            (*slot).to_string(),
            val(style_entry(family, *weight, *size, *line, *spacing)),
        );
    }
    out
}

fn shapes_json() -> Obj {
    let mut out = object();
    for (slot, radius) in SHAPES {
        let mut entry = object();
        entry.insert("radius".to_string(), text(java_float(*radius)));
        out.insert((*slot).to_string(), val(entry));
    }
    out
}

/// Port of `runTheme` (`src/main/kotlin/com/aacheck/themeface/ThemeFacade.kt:140`).
pub fn run_theme(scenario: String) -> Result<String, String> {
    let input: Value =
        serde_json::from_str(&scenario).map_err(|error| format!("JsonSyntaxException|{error}"))?;
    let empty = Obj::new();
    let input = input.as_object().unwrap_or(&empty);
    let action = string(input, "action").unwrap_or_default();
    let mut out = object();
    out.insert("action".to_string(), text(&action));
    // The facade catches every `Throwable` and reports it as an in-band `"error"` field, so
    // nothing inside this closure may escape `runTheme`; only unparseable input throws.
    let outcome: Result<Obj, String> = (|| {
        let mut result = object();
        match action.as_str() {
            // `AaCheckTheme(darkTheme = dark)`: picks `DarkColors` or `LightColors` by argument.
            "theme.colors" => {
                let dark = boolean(input, "dark", false);
                result.insert(
                    "colors".to_string(),
                    val(colors_json(if dark { DARK_COLORS } else { LIGHT_COLORS })),
                );
            }
            // `AaCheckTheme()` without an argument: `darkTheme = isSystemInDarkTheme()`, which
            // the stand-in seeds from `dark`, so this resolution is the only observable behavior.
            "theme.systemDark" => {
                let dark = boolean(input, "dark", false);
                result.insert(
                    "colors".to_string(),
                    val(colors_json(if dark { DARK_COLORS } else { LIGHT_COLORS })),
                );
            }
            "theme.typography" => {
                result.insert("typography".to_string(), val(typography_json()));
            }
            "theme.shapes" => {
                result.insert("shapes".to_string(), val(shapes_json()));
            }
            // `rememberThemeController(store)`: the initial mode comes from the store.
            "controller.create" => {
                let mode = parse_mode(&prefs_theme_mode(input).unwrap_or_else(|| "SYSTEM".into()))?;
                result.insert("mode".to_string(), text(mode));
                result.insert("stored".to_string(), text(mode));
            }
            // `ThemeController.select`: updates the mode and persists it through the store. The
            // initial store read happens first, exactly like `rememberThemeController(store)`.
            "controller.select" => {
                parse_mode(&prefs_theme_mode(input).unwrap_or_else(|| "SYSTEM".into()))?;
                let selected =
                    parse_mode(&string(input, "value").unwrap_or_else(|| "SYSTEM".into()))?;
                result.insert("mode".to_string(), text(selected));
                result.insert("stored".to_string(), text(selected));
            }
            // `AaCheckAppTheme(controller)`: SYSTEM follows the system, LIGHT/DARK pin the
            // scheme, and the controller is provided through `LocalThemeController`.
            "appTheme" => {
                let mode = parse_mode(&string(input, "mode").unwrap_or_else(|| "SYSTEM".into()))?;
                let dark = boolean(input, "dark", false);
                let dark_theme = match mode {
                    "SYSTEM" => dark,
                    "LIGHT" => false,
                    _ => true,
                };
                result.insert("mode".to_string(), text(mode));
                result.insert(
                    "colors".to_string(),
                    val(colors_json(if dark_theme {
                        DARK_COLORS
                    } else {
                        LIGHT_COLORS
                    })),
                );
                result.insert("localMode".to_string(), text(mode));
            }
            // Reading `LocalThemeController.current` without a provider runs the default factory.
            "local.missing" => {
                return Err("IllegalStateException|ThemeController not provided".to_string());
            }
            other => return Err(format!("UnknownAction|{other}")),
        }
        Ok(result)
    })();
    match outcome {
        Ok(result) => {
            out.insert("result".to_string(), val(result));
        }
        Err(message) => {
            out.insert("error".to_string(), text(message));
        }
    }
    gson(&val(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(scenario: &str) -> String {
        run_theme(scenario.to_string()).expect("runTheme never returns Err for recorded shapes")
    }

    #[test]
    fn light_palette_matches_source() {
        let out = run("{\"action\":\"theme.colors\",\"dark\":false}");
        assert!(out.contains("\"primary\":\"0xFF9C4A28\""));
        assert!(out.contains("\"scrim\":\"0xFF000000\""));
        assert!(out.contains("\"onBackground\":\"0xFF2B2118\""));
    }

    #[test]
    fn dark_palette_matches_source() {
        let out = run("{\"action\":\"theme.colors\",\"dark\":true}");
        assert!(out.contains("\"primary\":\"0xFFE6B295\""));
        assert!(!out.contains("0xFF9C4A28\",\"onPrimary"));
    }

    #[test]
    fn system_dark_resolves_through_default() {
        let dark = run("{\"action\":\"theme.systemDark\",\"dark\":true}");
        let light = run("{\"action\":\"theme.systemDark\",\"dark\":false}");
        assert!(dark.contains("\"primary\":\"0xFFE6B295\""));
        assert!(light.contains("\"primary\":\"0xFF9C4A28\""));
    }

    #[test]
    fn typography_and_shapes_use_java_float_format() {
        let out = run("{\"action\":\"theme.typography\"}");
        assert!(out.contains("\"fontSize\":\"57.0\""));
        assert!(out.contains("\"letterSpacing\":\"-0.5\""));
        assert!(out.contains("\"letterSpacing\":\"0.15\""));
        let shapes = run("{\"action\":\"theme.shapes\"}");
        assert!(shapes.contains("\"extraSmall\":{\"radius\":\"10.0\"}"));
        assert!(shapes.contains("\"extraLarge\":{\"radius\":\"32.0\"}"));
    }

    #[test]
    fn app_theme_resolves_mode_to_scheme() {
        let system_dark = run("{\"action\":\"appTheme\",\"mode\":\"SYSTEM\",\"dark\":true}");
        let light = run("{\"action\":\"appTheme\",\"mode\":\"LIGHT\",\"dark\":true}");
        let pinned_dark = run("{\"action\":\"appTheme\",\"mode\":\"DARK\",\"dark\":false}");
        assert!(system_dark.contains("\"localMode\":\"SYSTEM\""));
        assert!(system_dark.contains("\"primary\":\"0xFFE6B295\""));
        assert!(light.contains("\"primary\":\"0xFF9C4A28\""));
        assert!(pinned_dark.contains("\"primary\":\"0xFFE6B295\""));
    }

    #[test]
    fn select_persists_through_store() {
        let out = run(
            "{\"action\":\"controller.select\",\"prefs\":{\"theme_mode\":\"DARK\"},\"value\":\"SYSTEM\"}",
        );
        assert!(out.contains("\"mode\":\"SYSTEM\""));
        assert!(out.contains("\"stored\":\"SYSTEM\""));
    }

    #[test]
    fn invalid_enum_value_reproduces_valueof_error() {
        let out = run("{\"action\":\"controller.select\",\"value\":\"NOPE\"}");
        assert_eq!(
            out,
            "{\"action\":\"controller.select\",\"error\":\"IllegalArgumentException|No enum constant com.aacheck.app.core.ThemeMode.NOPE\"}"
        );
    }

    #[test]
    fn unprovided_local_reproduces_the_default_factory_error() {
        let out = run("{\"action\":\"local.missing\"}");
        assert_eq!(
            out,
            "{\"action\":\"local.missing\",\"error\":\"IllegalStateException|ThemeController not provided\"}"
        );
    }

    #[test]
    fn unknown_action_is_reported_like_the_facade() {
        let out = run("{\"action\":\"bogus\"}");
        assert_eq!(
            out,
            "{\"action\":\"bogus\",\"error\":\"UnknownAction|bogus\"}"
        );
    }
}
