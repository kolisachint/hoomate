//! The choices the Settings screens offer, the same on the Mac and the iPhone: emoji, idle
//! times, and the reasoning efforts a model takes.

use hoomate_protocol::ModelChoice;

/// The emoji the picker offers for groups and channels.
pub const EMOJI: [&str; 24] = [
    "🏠", "💼", "🏡", "🌱", "📚", "🧪", "🛠️", "💡", "🎨", "🎵", "✈️", "🧾", "💰", "❤️", "📦", "🗂️",
    "🤖", "📝", "🚀", "🔒", "🧠", "📈", "🎮", "🍳",
];

/// "Close idle sessions after": minutes and words (0: never).
pub const IDLE: [(u32, &str); 4] = [
    (15, "15 min"),
    (30, "30 min"),
    (120, "2 hours"),
    (0, "Never"),
];

/// An effort's words: `medium` reads "Medium".
pub fn effort_label(e: &str) -> String {
    let mut c = e.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// The efforts to offer for `model`: its own, else the first listed model's, else the usual
/// three.
pub fn efforts_for(models: &[ModelChoice], model: Option<&str>) -> Vec<String> {
    let listed = model
        .and_then(|m| models.iter().find(|c| c.id == m))
        .or_else(|| models.first())
        .map(|m| m.efforts.clone())
        .unwrap_or_default();
    if listed.is_empty() {
        vec!["low".into(), "medium".into(), "high".into()]
    } else {
        listed
    }
}

/// The words for the model a setting names: "Host default" for none, the listed name, or the
/// id with "(not listed)" when hoocode no longer offers it.
pub fn model_label(models: &[ModelChoice], model: Option<&str>) -> String {
    match model {
        None => "Host default".into(),
        Some(id) => models
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| format!("{id} (not listed)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, efforts: &[&str]) -> ModelChoice {
        ModelChoice {
            id: id.into(),
            name: id.to_uppercase(),
            efforts: efforts.iter().map(|e| e.to_string()).collect(),
            default_effort: None,
        }
    }

    #[test]
    fn efforts_come_from_the_model_or_the_usual_three() {
        let models = [model("a", &["low", "high"]), model("b", &[])];
        assert_eq!(efforts_for(&models, Some("a")), ["low", "high"]);
        assert_eq!(efforts_for(&models, None), ["low", "high"], "first listed");
        assert_eq!(efforts_for(&models, Some("b")), ["low", "medium", "high"]);
        assert_eq!(efforts_for(&[], None), ["low", "medium", "high"]);
        assert_eq!(effort_label("medium"), "Medium");
    }

    #[test]
    fn a_model_reads_by_its_name() {
        let models = [model("a", &[])];
        assert_eq!(model_label(&models, None), "Host default");
        assert_eq!(model_label(&models, Some("a")), "A");
        assert_eq!(model_label(&models, Some("gone")), "gone (not listed)");
    }
}
