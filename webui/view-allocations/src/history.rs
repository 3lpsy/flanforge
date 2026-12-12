//! The durable history: server-paged by cursor, with client search, filter,
//! sort, and pagination over the loaded window.

use dioxus::prelude::*;
use flanforge_webui_component_table::{
    FilterSelect, Pager, SearchBox, Sort, SortableTh, distinct, is_row_match, page_slice,
};
use flanforge_webui_component_widgets::{ErrorState, StateBadge, human_time, now_secs, short_id};
use flanforge_webui_provider_api::{ApiClientError, use_api};
use flanforge_wire::AllocationRecordView;

#[component]
pub fn HistoryTable() -> Element {
    let api = use_api();
    let mut records = use_signal(Vec::<AllocationRecordView>::new);
    let mut cursor = use_signal(|| Option::<String>::None);
    let mut error = use_signal(|| Option::<ApiClientError>::None);
    let mut loaded_once = use_signal(|| false);
    let query = use_signal(String::new);
    let state_filter = use_signal(String::new);
    let profile_filter = use_signal(String::new);
    let page = use_signal(|| 1_usize);
    let per_page = use_signal(|| 25_usize);
    let sort = use_signal(|| ("updated", false) as Sort);

    let load_more = move || {
        spawn(async move {
            let before = cursor();
            match api
                .client()
                .allocation_history(100, before.as_deref())
                .await
            {
                Ok(fetched) => {
                    records.write().extend(fetched.items);
                    cursor.set(fetched.next_cursor);
                    loaded_once.set(true);
                }
                Err(fetch_error) => error.set(Some(fetch_error)),
            }
        });
    };
    use_future(move || async move {
        load_more();
    });

    let all = records.read().clone();
    let rows = filtered(&all, &query(), &state_filter(), &profile_filter(), sort());
    let shown = page_slice(&rows, page(), per_page());
    let now = now_secs();
    rsx! {
        if let Some(error) = error() {
            ErrorState { err: error, what: "allocation history".to_owned() }
        }
        div { class: "table-controls",
            SearchBox { query, page, placeholder: "Search history…" }
            FilterSelect { label: "state", options: distinct(&all, |r| r.state.clone()), selected: state_filter, page }
            FilterSelect { label: "profile", options: distinct(&all, |r| r.profile.clone()), selected: profile_filter, page }
            if cursor().is_some() {
                button { class: "btn", onclick: move |_| load_more(), "Load older" }
            }
        }
        div { class: "table-wrap",
            table { class: "table",
                thead { tr {
                    SortableTh { label: "id", sort_key: "id", sort }
                    SortableTh { label: "profile", sort_key: "profile", sort }
                    SortableTh { label: "state", sort_key: "state", sort }
                    SortableTh { label: "repository", sort_key: "repository", sort }
                    SortableTh { label: "run", sort_key: "run", sort }
                    SortableTh { label: "updated", sort_key: "updated", sort }
                    th { "error" }
                } }
                tbody {
                    if shown.is_empty() {
                        tr { td { colspan: 7, class: "muted center",
                            if loaded_once() && all.is_empty() { "No history yet." } else { "No records match." }
                        } }
                    }
                    for record in shown {
                        tr {
                            td {
                                Link { to: format!("/allocations/{}", record.id),
                                    "{short_id(&record.id)}"
                                }
                            }
                            td { "{record.profile}" }
                            td { StateBadge { state: record.state.clone() } }
                            td { "{record.repository}" }
                            td { "{record.run_id}.{record.run_attempt}" }
                            td { class: "muted", "{human_time(record.updated_at_unix, now)}" }
                            td { class: "muted", "{record.error.as_deref().unwrap_or(\"\")}" }
                        }
                    }
                }
            }
        }
        Pager { page, per_page, total_rows: rows.len(), noun: "loaded records" }
    }
}

fn filtered(
    all: &[AllocationRecordView],
    query: &str,
    state: &str,
    profile: &str,
    (key, ascending): Sort,
) -> Vec<AllocationRecordView> {
    let mut rows: Vec<AllocationRecordView> = all
        .iter()
        .filter(|row| state.is_empty() || row.state == state)
        .filter(|row| profile.is_empty() || row.profile == profile)
        .filter(|row| {
            is_row_match(
                query,
                &[
                    &row.id,
                    &row.profile,
                    &row.state,
                    &row.repository,
                    &row.vm_name,
                    &row.run_id.to_string(),
                    row.error.as_deref().unwrap_or(""),
                ],
            )
        })
        .cloned()
        .collect();
    rows.sort_by(|left, right| {
        let ordering = match key {
            "id" => left.id.cmp(&right.id),
            "profile" => left.profile.cmp(&right.profile),
            "state" => left.state.cmp(&right.state),
            "repository" => left.repository.cmp(&right.repository),
            "run" => (left.run_id, left.run_attempt).cmp(&(right.run_id, right.run_attempt)),
            _ => left.updated_at_unix.cmp(&right.updated_at_unix),
        };
        if ascending {
            ordering
        } else {
            ordering.reverse()
        }
    });
    rows
}
