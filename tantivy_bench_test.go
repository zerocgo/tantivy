package tantivy

import (
	"fmt"
	"testing"
)

func buildBenchIndex(b *testing.B, count int) *Index {
	b.Helper()
	schema, err := SchemaBuild([]FieldSpec{
		U64Field("id"),
		TextField("title"),
		TextField("body"),
	})
	if err != nil {
		b.Fatalf("SchemaBuild: %v", err)
	}
	defer schema.Close()

	idx, err := IndexOpenInRam(schema)
	if err != nil {
		b.Fatalf("IndexOpenInRam: %v", err)
	}
	writer, err := idx.Writer(32_000_000)
	if err != nil {
		idx.Close()
		b.Fatalf("Writer: %v", err)
	}
	defer writer.Close()

	topics := []string{
		"zero cgo rust search engine with bm25 scoring",
		"vector graphics rendering and path tessellation",
		"streaming html rewriter using css selectors",
		"embedded javascript runtime with promise scheduling",
		"simd regular expressions and multi pattern matching",
	}
	for i := range count {
		topic := topics[i%len(topics)]
		_, err := writer.AddDocument([]FieldEntry{
			U64Entry("id", uint64(i)),
			TextEntry("title", fmt.Sprintf("Document %d about %s", i, topic)),
			TextEntry("body", fmt.Sprintf("Section %d explains %s in production Go services with fast indexing and ranking.", i, topic)),
		})
		if err != nil {
			idx.Close()
			b.Fatalf("AddDocument: %v", err)
		}
	}
	if _, err := writer.Commit(); err != nil {
		idx.Close()
		b.Fatalf("Commit: %v", err)
	}
	if err := idx.Reload(); err != nil {
		idx.Close()
		b.Fatalf("Reload: %v", err)
	}
	return idx
}

func BenchmarkSearchBM25_1kDocs(b *testing.B) {
	initTestLib(b)
	idx := buildBenchIndex(b, 1000)
	defer idx.Close()

	fields := []string{"title", "body"}
	b.ResetTimer()
	for b.Loop() {
		if _, err := idx.Search("rust search engine", fields, 10); err != nil {
			b.Fatalf("Search: %v", err)
		}
	}
}

func BenchmarkSearchPhrase_1kDocs(b *testing.B) {
	initTestLib(b)
	idx := buildBenchIndex(b, 1000)
	defer idx.Close()

	fields := []string{"title", "body"}
	b.ResetTimer()
	for b.Loop() {
		if _, err := idx.Search(`"zero cgo" AND bm25`, fields, 10); err != nil {
			b.Fatalf("Search phrase: %v", err)
		}
	}
}

func BenchmarkFuzzySearch_1kDocs(b *testing.B) {
	initTestLib(b)
	idx := buildBenchIndex(b, 1000)
	defer idx.Close()

	b.ResetTimer()
	for b.Loop() {
		if _, err := idx.FuzzySearch("body", "tessellaton", 1, true, 10); err != nil {
			b.Fatalf("FuzzySearch: %v", err)
		}
	}
}
