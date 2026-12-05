### tantivy

[![CI](https://github.com/zerocgo/tantivy/actions/workflows/ci.yml/badge.svg)](https://github.com/zerocgo/tantivy/actions/workflows/ci.yml)
[![Go Reference](https://pkg.go.dev/badge/github.com/zerocgo/tantivy.svg)](https://pkg.go.dev/github.com/zerocgo/tantivy)

Zero-`cgo` Go bindings for [`tantivy`](https://github.com/quickwit-oss/tantivy) powered by [`scarf`](https://github.com/ekesti/scarf).

Provides an embedded BM25 full-text search engine with in-RAM and memory-mapped on-disk indexes, built-in pure-Rust CJK bigram tokenization (Chinese/Japanese/Korean with zero external dictionary bloat), pagination with exact hit counts, fast-field sorting, HTML snippet highlighting, fuzzy search, hierarchical facet counts, typed numeric/date/bytes/facet fields, and term deletion with `CGO_ENABLED=0` across 64-bit `linux`, `darwin`, and `windows` (`amd64` and `arm64`).

#### Usage

```sh
go get github.com/zerocgo/tantivy
```

```go
schema, err := tantivy.SchemaBuild([]tantivy.FieldSpec{
	tantivy.U64Field("id"),
	tantivy.CjkTextField("title"),
	tantivy.TextField("body"),
	tantivy.DateField("published_at"),
	tantivy.FacetField("lang"),
})
if err != nil {
	log.Fatal(err)
}
defer schema.Close()

idx, err := tantivy.IndexOpenOrCreate("./index", schema)
if err != nil {
	log.Fatal(err)
}
defer idx.Close()

writer, err := idx.Writer(50_000_000)
if err != nil {
	log.Fatal(err)
}
defer writer.Close()

_, err = writer.AddDocument([]tantivy.FieldEntry{
	tantivy.U64Entry("id", 1),
	tantivy.TextEntry("title", "零拷贝 Rust 全文检索引擎"),
	tantivy.TextEntry("body", "Embedded Rust full-text search with Tantivy from Go."),
	tantivy.DateEntry("published_at", 1_700_000_100),
	tantivy.FacetEntry("lang", "/lang/rust"),
})
if err != nil {
	log.Fatal(err)
}
if _, err := writer.Commit(); err != nil {
	log.Fatal(err)
}
if err := idx.Reload(); err != nil {
	log.Fatal(err)
}

// Pagination + fast-field sorting + HTML snippet highlighting
sortBy := "published_at"
highlight := "body"
opts := tantivy.DefaultSearchOptions(10)
opts.SortBy = &sortBy
opts.SortDesc = true
opts.HighlightField = &highlight

res, err := idx.SearchWithOptions("tantivy", []string{"title", "body"}, opts)
if err != nil {
	log.Fatal(err)
}
fmt.Printf("total=%d\n", res.TotalHits)
for _, hit := range res.Hits {
	id, _ := hit.U64("id")
	title, _ := hit.Text("title")
	snippet := ""
	if hit.Snippet != nil {
		snippet = *hit.Snippet
	}
	fmt.Printf("doc=%d title=%q snippet=%q\n", id, title, snippet)
}

// CJK full-text search, fuzzy matching, and facet aggregation
cjkHits, _ := idx.Search("全文检索", []string{"title"}, 10)
fuzzyHits, _ := idx.FuzzySearch("body", "tamtivy", 1, true, 10)
facets, _ := idx.FacetCounts("tantivy", []string{"body"}, "lang", "/lang")
_, _, _ = cjkHits, fuzzyHits, facets
```

#### Benchmarks

Measured on Linux `amd64` (Ryzen 7 PRO 8840HS, Go 1.27.3 `CGO_ENABLED=0`, 1,000 in-RAM indexed documents, top-10 results, release `cdylib` with `lto = "fat"`, reproducible via `just bench`):

| Workload | Time/op | Go Heap Allocs |
| --- | ---: | ---: |
| BM25 full-text `Search` (`rust search engine`) | `23.8 µs` | `3.7 KB` (`81 allocs`) |
| Phrase + boolean `Search` (`"zero cgo" AND bm25`) | `41.2 µs` | `3.7 KB` (`81 allocs`) |
| `FuzzySearch` (edit distance 1) | `28.9 µs` | `3.8 KB` (`81 allocs`) |

### License

[MIT](LICENSE). Made by [Ray](https://github.com/so1ve) & [Ekesti Labs](https://github.com/ekesti) with ♥️
