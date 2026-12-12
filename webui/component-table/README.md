# flanforge-webui-component-table

The client-side table kit every list screen uses. wasm only.

- `SortableTh`, `SearchBox`, `FilterSelect` and `Pager` render and mutate
  state the screen owns in its own signals, so every table behaves the same.
- Pure helpers the screens filter, sort and page with: `Sort`,
  `is_row_match`, `distinct`, `page_slice` and `total_pages`.
