### tantivy

[![CI](https://github.com/zerocgo/tantivy/actions/workflows/ci.yml/badge.svg)](https://github.com/zerocgo/tantivy/actions/workflows/ci.yml)
[![Go Reference](https://pkg.go.dev/badge/github.com/zerocgo/tantivy.svg)](https://pkg.go.dev/github.com/zerocgo/tantivy)

Zero-`cgo` Go bindings for [`tantivy`](https://github.com/quickwit-oss/tantivy) powered by [`scarf`](https://github.com/ekesti/scarf).

Provides an embedded BM25 full-text search engine with in-RAM and memory-mapped on-disk indexes, phrase and boolean queries, typed numeric fields, and term deletion with `CGO_ENABLED=0` across 64-bit `linux`, `darwin`, and `windows` (`amd64` and `arm64`).

#### Usage

```sh
go get github.com/zerocgo/tantivy
```

```go
schema, err := tantivy.SchemaBuild([]tantivy.FieldSpec{
	tantivy.U64Field("id"),
	tantivy.TextField("title"),
	tantivy.TextField("body"),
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
	tantivy.TextEntry("title", "Zero CGO Search"),
	tantivy.TextEntry("body", "Embedded Rust full-text search from Go."),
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

hits, err := idx.Search(`"zero cgo" AND rust`, []string{"title", "body"}, 10)
if err != nil {
	log.Fatal(err)
}
for _, hit := range hits {
	id, _ := hit.U64("id")
	title, _ := hit.Text("title")
	fmt.Printf("doc=%d score=%.2f title=%q\n", id, hit.Score, title)
}
```

### License

[MIT](LICENSE). Made by [Ray](https://github.com/so1ve) & [Ekesti Labs](https://github.com/ekesti) with ♥️
