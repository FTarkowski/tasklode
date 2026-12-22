use super::*;

#[derive(Deserialize)]
struct Issue {
    number: u64,
    title: String,
    body: Option<String>,
    state: String,
    url: String,
    #[serde(rename = "createdAt")]
    created: Option<String>,
    #[serde(default)]
    labels: Vec<Label>,
    #[serde(default)]
    assignees: Vec<Assignee>,
}

#[derive(Deserialize)]
struct Label {
    name: String,
}

#[derive(Deserialize)]
struct Assignee {
    login: String,
}

pub(super) fn parse(source: &str, ctx: &Adapter<'_>, report: &mut ImportReport) -> Vec<Item<Row>> {
    let entries = match serde_json::from_str::<Vec<serde_json::Value>>(source) {
        Ok(entries) => entries,
        Err(error) => {
            return vec![(
                error.line().max(1),
                Err("expected a JSON array of issues".into()),
            )];
        }
    };
    let members = ctx.members();
    entries
        .into_iter()
        .enumerate()
        .map(|(index, value)| {
            let line = index + 1;
            let item = serde_json::from_value::<Issue>(value)
                .map_err(|error| error.to_string())
                .and_then(|entry| {
                    // GitHub often stores CRLF; task files use LF.
                    let mut body = entry.body.unwrap_or_default().replace("\r\n", "\n");
                    append_body(
                        &mut body,
                        &format!("GitHub #{}: {}", entry.number, entry.url),
                    );
                    Ok(Row {
                        task: NewTask {
                            title: entry.title,
                            body: Some(body),
                            status: ctx.external_status(&entry.state)?,
                            tags: entry.labels.into_iter().map(|label| label.name).collect(),
                            assignees: assignees(
                                entry.assignees.into_iter().map(|user| user.login),
                                &members,
                                line,
                                report,
                            ),
                            ..Default::default()
                        },
                        created: created(entry.created.as_deref())?,
                        ..Default::default()
                    })
                });
            (line, item)
        })
        .collect()
}
