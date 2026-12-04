package tantivy

import (
	"bytes"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	scarf "github.com/ekesti/scarf/runtime"
)

func initTestLib(t testing.TB) {
	t.Helper()
	if p := os.Getenv("SCARF_TEST_LIB"); p != "" {
		SetDefaultOptions(scarf.WithPath(p))
		if err := Init(); err != nil {
			t.Fatalf("Init(%q): %v", p, err)
		}
		return
	}
	if err := Init(); err != nil {
		if os.Getenv("SCARF_REQUIRE_EMBEDDED") != "" {
			t.Fatalf("Init (embedded required): %v", err)
		}
		t.Skipf("no embedded library and SCARF_TEST_LIB is unset: %v", err)
	}
}

func testSchema(t testing.TB) *Schema {
	t.Helper()
	schema, err := SchemaBuild([]FieldSpec{
		U64Field("id"),
		StringField("slug"),
		TextField("title"),
		TextField("body"),
		I64Field("delta"),
		F64Field("weight"),
	})
	if err != nil {
		t.Fatalf("SchemaBuild: %v", err)
	}
	t.Cleanup(schema.Close)
	return schema
}

func TestInRAMSearchRankingPhraseAndDelete(t *testing.T) {
	initTestLib(t)

	schema := testSchema(t)
	idx, err := IndexOpenInRam(schema)
	if err != nil {
		t.Fatalf("IndexOpenInRam: %v", err)
	}
	defer idx.Close()

	writer, err := idx.Writer(15_000_000)
	if err != nil {
		t.Fatalf("Writer: %v", err)
	}
	defer writer.Close()

	docs := [][]FieldEntry{
		{
			U64Entry("id", 1),
			TextEntry("slug", "zero-cgo-rust"),
			TextEntry("title", "Zero CGO Rust Search Engine"),
			TextEntry("body", "Tantivy brings fast zero cgo full-text search in rust for Go applications."),
			I64Entry("delta", -5),
			F64Entry("weight", 1.5),
		},
		{
			U64Entry("id", 2),
			TextEntry("slug", "rust-intro"),
			TextEntry("title", "Rust Systems Programming"),
			TextEntry("body", "Rust provides memory safety without garbage collection."),
			I64Entry("delta", 10),
			F64Entry("weight", 2.25),
		},
		{
			U64Entry("id", 3),
			TextEntry("slug", "rust-rust-rust"),
			TextEntry("title", "Rust Search Guide for Rust Developers"),
			TextEntry("body", "Building fast rust search indexes with rust and BM25 ranking."),
			I64Entry("delta", 42),
			F64Entry("weight", 3.5),
		},
	}

	for _, doc := range docs {
		if _, err := writer.AddDocument(doc); err != nil {
			t.Fatalf("AddDocument: %v", err)
		}
	}
	if _, err := writer.Commit(); err != nil {
		t.Fatalf("Commit: %v", err)
	}
	if err := idx.Reload(); err != nil {
		t.Fatalf("Reload: %v", err)
	}
	if got := idx.NumDocs(); got != 3 {
		t.Fatalf("NumDocs = %d, want 3", got)
	}

	// BM25 ranking: doc 3 mentions "rust" and "search" repeatedly so it should outrank doc 2.
	hits, err := idx.Search("rust search", []string{"title", "body"}, 10)
	if err != nil {
		t.Fatalf("Search bm25: %v", err)
	}
	if len(hits) != 3 {
		t.Fatalf("bm25 hits = %d, want 3", len(hits))
	}
	if hits[0].Score < hits[1].Score || hits[1].Score < hits[2].Score {
		t.Fatalf("scores not descending: %v, %v, %v", hits[0].Score, hits[1].Score, hits[2].Score)
	}
	lastID, ok := hits[len(hits)-1].U64("id")
	if !ok || lastID != 2 {
		t.Fatalf("lowest-ranked doc id = %d (ok=%v), want 2", lastID, ok)
	}

	// Phrase and boolean query.
	phraseHits, err := idx.Search(`"zero cgo" AND rust`, []string{"title", "body"}, 10)
	if err != nil {
		t.Fatalf("Search phrase: %v", err)
	}
	if len(phraseHits) != 1 {
		t.Fatalf("phrase hits = %d, want 1", len(phraseHits))
	}
	id, ok := phraseHits[0].U64("id")
	if !ok || id != 1 {
		t.Fatalf("phrase hit id = %d (ok=%v), want 1", id, ok)
	}
	title, ok := phraseHits[0].Text("title")
	if !ok || title != "Zero CGO Rust Search Engine" {
		t.Fatalf("phrase hit title = %q (ok=%v)", title, ok)
	}

	// Delete by u64 term.
	if _, err := writer.DeleteTermU64("id", 1); err != nil {
		t.Fatalf("DeleteTermU64: %v", err)
	}
	if _, err := writer.Commit(); err != nil {
		t.Fatalf("Commit after DeleteTermU64: %v", err)
	}
	if err := idx.Reload(); err != nil {
		t.Fatalf("Reload after DeleteTermU64: %v", err)
	}
	if got := idx.NumDocs(); got != 2 {
		t.Fatalf("NumDocs after u64 delete = %d, want 2", got)
	}

	// Delete by string term.
	if _, err := writer.DeleteTermText("slug", "rust-intro"); err != nil {
		t.Fatalf("DeleteTermText: %v", err)
	}
	if _, err := writer.Commit(); err != nil {
		t.Fatalf("Commit after DeleteTermText: %v", err)
	}
	if err := idx.Reload(); err != nil {
		t.Fatalf("Reload after DeleteTermText: %v", err)
	}
	if got := idx.NumDocs(); got != 1 {
		t.Fatalf("NumDocs after text delete = %d, want 1", got)
	}

	// Rollback discards uncommitted documents.
	if _, err := writer.AddDocument([]FieldEntry{
		U64Entry("id", 99),
		TextEntry("slug", "rolled-back"),
		TextEntry("title", "Uncommitted"),
		TextEntry("body", "Should never appear"),
	}); err != nil {
		t.Fatalf("AddDocument rollback candidate: %v", err)
	}
	if _, err := writer.Rollback(); err != nil {
		t.Fatalf("Rollback: %v", err)
	}
	if err := idx.Reload(); err != nil {
		t.Fatalf("Reload after rollback: %v", err)
	}
	if got := idx.NumDocs(); got != 1 {
		t.Fatalf("NumDocs after rollback = %d, want 1", got)
	}
}

func TestCJKSearchPaginationSortSnippetsFuzzyFacetsAndFields(t *testing.T) {
	initTestLib(t)

	schema, err := SchemaBuild([]FieldSpec{
		U64Field("id"),
		CjkTextField("cjk_title"),
		TextField("body"),
		DateField("published_at"),
		BytesField("raw_meta"),
		FacetField("lang"),
	})
	if err != nil {
		t.Fatalf("SchemaBuild: %v", err)
	}
	defer schema.Close()

	idx, err := IndexOpenInRam(schema)
	if err != nil {
		t.Fatalf("IndexOpenInRam: %v", err)
	}
	defer idx.Close()

	writer, err := idx.Writer(15_000_000)
	if err != nil {
		t.Fatalf("Writer: %v", err)
	}
	defer writer.Close()

	docs := [][]FieldEntry{
		{
			U64Entry("id", 1),
			TextEntry("cjk_title", "零拷贝 Rust 全文检索引擎"),
			TextEntry("body", "Tantivy delivers fast embedded full-text search for Rust services."),
			DateEntry("published_at", 1_700_000_100),
			BytesEntry("raw_meta", []byte{0xde, 0xad, 0xbe, 0xef}),
			FacetEntry("lang", "/lang/rust"),
		},
		{
			U64Entry("id", 2),
			TextEntry("cjk_title", "Go 语言零拷贝绑定实战"),
			TextEntry("body", "Zero-cgo Go bindings embed Tantivy with zero C compiler setup."),
			DateEntry("published_at", 1_700_000_300),
			BytesEntry("raw_meta", []byte{0x01, 0x02, 0x03}),
			FacetEntry("lang", "/lang/go"),
		},
		{
			U64Entry("id", 3),
			TextEntry("cjk_title", "高性能全文检索与分面统计"),
			TextEntry("body", "Tantivy supports pagination, fast-field sorting, snippets, and facets in Rust."),
			DateEntry("published_at", 1_700_000_200),
			BytesEntry("raw_meta", []byte{0xaa, 0xbb}),
			FacetEntry("lang", "/lang/rust"),
		},
		{
			U64Entry("id", 4),
			TextEntry("cjk_title", "日本語テストと한국어 검색"),
			TextEntry("body", "Multilingual Tantivy search for Go developers."),
			DateEntry("published_at", 1_700_000_400),
			BytesEntry("raw_meta", []byte{0x04}),
			FacetEntry("lang", "/lang/go"),
		},
	}

	for _, doc := range docs {
		if _, err := writer.AddDocument(doc); err != nil {
			t.Fatalf("AddDocument: %v", err)
		}
	}
	if _, err := writer.Commit(); err != nil {
		t.Fatalf("Commit: %v", err)
	}
	if err := idx.Reload(); err != nil {
		t.Fatalf("Reload: %v", err)
	}

	// 1. CJK Chinese bigram search ("零拷贝" matches docs 1 & 2; "全文检索" matches docs 1 & 3).
	zeroCopyHits, err := idx.Search("零拷贝", []string{"cjk_title"}, 10)
	if err != nil {
		t.Fatalf("Search CJK 零拷贝: %v", err)
	}
	if len(zeroCopyHits) != 2 {
		t.Fatalf("CJK 零拷贝 hits = %d, want 2", len(zeroCopyHits))
	}

	fullTextHits, err := idx.Search("全文检索", []string{"cjk_title"}, 10)
	if err != nil {
		t.Fatalf("Search CJK 全文检索: %v", err)
	}
	if len(fullTextHits) != 2 {
		t.Fatalf("CJK 全文检索 hits = %d, want 2", len(fullTextHits))
	}

	// Verify Date, Bytes, and Facet round-trip on doc 1.
	var doc1Hit *SearchHit
	for i := range fullTextHits {
		if id, ok := fullTextHits[i].U64("id"); ok && id == 1 {
			doc1Hit = &fullTextHits[i]
			break
		}
	}
	if doc1Hit == nil {
		t.Fatalf("expected doc 1 in 全文检索 hits")
	}
	if ts, ok := doc1Hit.Date("published_at"); !ok || ts != 1_700_000_100 {
		t.Fatalf("doc 1 Date = %d (ok=%v), want 1700000100", ts, ok)
	}
	if raw, ok := doc1Hit.Bytes("raw_meta"); !ok || !bytes.Equal(raw, []byte{0xde, 0xad, 0xbe, 0xef}) {
		t.Fatalf("doc 1 Bytes = %x (ok=%v), want deadbeef", raw, ok)
	}
	if facet, ok := doc1Hit.Facet("lang"); !ok || facet != "/lang/rust" {
		t.Fatalf("doc 1 Facet = %q (ok=%v), want /lang/rust", facet, ok)
	}

	// 2. SearchWithOptions: pagination (offset=1, limit=2), exact TotalHits=4, sort by Date desc, HTML snippet highlighting.
	sortField := "published_at"
	highlightField := "body"
	opts := DefaultSearchOptions(2)
	opts.Offset = 1
	opts.SortBy = &sortField
	opts.SortDesc = true
	opts.HighlightField = &highlightField
	opts.HighlightMaxChars = 120

	res, err := idx.SearchWithOptions("tantivy", []string{"body"}, opts)
	if err != nil {
		t.Fatalf("SearchWithOptions: %v", err)
	}
	if res.TotalHits != 4 {
		t.Fatalf("TotalHits = %d, want 4", res.TotalHits)
	}
	if len(res.Hits) != 2 {
		t.Fatalf("len(Hits) = %d, want 2", len(res.Hits))
	}
	// Sorted by published_at desc: [doc4 (400), doc2 (300), doc3 (200), doc1 (100)] -> offset 1 yields doc2, doc3.
	firstID, ok := res.Hits[0].U64("id")
	if !ok || firstID != 2 {
		t.Fatalf("page hit[0] id = %d (ok=%v), want 2", firstID, ok)
	}
	secondID, ok := res.Hits[1].U64("id")
	if !ok || secondID != 3 {
		t.Fatalf("page hit[1] id = %d (ok=%v), want 3", secondID, ok)
	}
	if res.Hits[0].Snippet == nil || !strings.Contains(*res.Hits[0].Snippet, "<b>Tantivy</b>") {
		t.Fatalf("unexpected snippet on hit[0]: %v", res.Hits[0].Snippet)
	}

	// Ascending fast-field sort check on u64 id.
	idField := "id"
	ascOpts := DefaultSearchOptions(2)
	ascOpts.SortBy = &idField
	ascOpts.SortDesc = false
	ascRes, err := idx.SearchWithOptions("tantivy", []string{"body"}, ascOpts)
	if err != nil {
		t.Fatalf("SearchWithOptions asc: %v", err)
	}
	if id0, _ := ascRes.Hits[0].U64("id"); id0 != 1 {
		t.Fatalf("asc hit[0] id = %d, want 1", id0)
	}
	if id1, _ := ascRes.Hits[1].U64("id"); id1 != 2 {
		t.Fatalf("asc hit[1] id = %d, want 2", id1)
	}

	// 3. FuzzySearch with typo "tamtivy" (edit distance 1 from "tantivy").
	fuzzyHits, err := idx.FuzzySearch("body", "tamtivy", 1, true, 10)
	if err != nil {
		t.Fatalf("FuzzySearch: %v", err)
	}
	if len(fuzzyHits) != 4 {
		t.Fatalf("FuzzySearch(tamtivy) hits = %d, want 4", len(fuzzyHits))
	}

	// 4. FacetCounts on "/lang/rust" and "/lang/go".
	counts, err := idx.FacetCounts("tantivy", []string{"body"}, "lang", "/lang")
	if err != nil {
		t.Fatalf("FacetCounts: %v", err)
	}
	wantCounts := map[string]uint64{
		"/lang/go":   2,
		"/lang/rust": 2,
	}
	if len(counts) != len(wantCounts) {
		t.Fatalf("FacetCounts len = %d (%+v), want %d", len(counts), counts, len(wantCounts))
	}
	for _, fc := range counts {
		if want, ok := wantCounts[fc.Path]; !ok || fc.Count != want {
			t.Fatalf("unexpected facet count %+v", fc)
		}
	}
}

func TestOnDiskPersistenceAndTypedErrors(t *testing.T) {
	initTestLib(t)

	dir := filepath.Join(t.TempDir(), "index")
	schema, err := SchemaBuild([]FieldSpec{
		U64Field("id"),
		StringField("slug"),
		CjkTextField("title"),
		TextField("body"),
	})
	if err != nil {
		t.Fatalf("SchemaBuild: %v", err)
	}
	defer schema.Close()

	idx, err := IndexOpenOrCreate(dir, schema)
	if err != nil {
		t.Fatalf("IndexOpenOrCreate: %v", err)
	}

	writer, err := idx.Writer(15_000_000)
	if err != nil {
		idx.Close()
		t.Fatalf("Writer: %v", err)
	}

	if _, err := writer.AddDocument([]FieldEntry{
		U64Entry("id", 7),
		TextEntry("slug", "disk-doc"),
		TextEntry("title", "持久化零拷贝索引"),
		TextEntry("body", "Indexed on disk with zero cgo bindings."),
	}); err != nil {
		writer.Close()
		idx.Close()
		t.Fatalf("AddDocument: %v", err)
	}
	if _, err := writer.Commit(); err != nil {
		writer.Close()
		idx.Close()
		t.Fatalf("Commit: %v", err)
	}
	if err := writer.WaitMergingThreads(); err != nil {
		writer.Close()
		idx.Close()
		t.Fatalf("WaitMergingThreads: %v", err)
	}

	// Writer is closed after WaitMergingThreads.
	_, err = writer.Commit()
	var closedErr TantivyErrorWriterClosed
	if !errors.As(err, &closedErr) {
		t.Fatalf("expected TantivyErrorWriterClosed, got %T (%v)", err, err)
	}

	writer.Close()
	idx.Close()

	reopened, err := IndexOpenExisting(dir)
	if err != nil {
		t.Fatalf("IndexOpenExisting: %v", err)
	}
	defer reopened.Close()

	if got := reopened.NumDocs(); got != 1 {
		t.Fatalf("reopened NumDocs = %d, want 1", got)
	}
	hits, err := reopened.Search(`"zero cgo"`, []string{"body"}, 5)
	if err != nil {
		t.Fatalf("reopened Search: %v", err)
	}
	if len(hits) != 1 {
		t.Fatalf("reopened hits = %d, want 1", len(hits))
	}
	if id, ok := hits[0].U64("id"); !ok || id != 7 {
		t.Fatalf("reopened hit id = %d (ok=%v), want 7", id, ok)
	}
	cjkHits, err := reopened.Search("零拷贝", []string{"title"}, 5)
	if err != nil {
		t.Fatalf("reopened CJK Search: %v", err)
	}
	if len(cjkHits) != 1 {
		t.Fatalf("reopened CJK hits = %d, want 1", len(cjkHits))
	}

	// Invalid query returns TantivyErrorQuery.
	_, err = reopened.Search("title:(unclosed", []string{"title"}, 5)
	var queryErr TantivyErrorQuery
	if !errors.As(err, &queryErr) {
		t.Fatalf("expected TantivyErrorQuery, got %T (%v)", err, err)
	}

	// Unknown field returns TantivyErrorInvalidField.
	_, err = reopened.Search("hello", []string{"nonexistent"}, 5)
	var fieldErr TantivyErrorInvalidField
	if !errors.As(err, &fieldErr) {
		t.Fatalf("expected TantivyErrorInvalidField, got %T (%v)", err, err)
	}

	// Empty schema returns TantivyErrorSchema.
	_, err = SchemaBuild(nil)
	var schemaErr TantivyErrorSchema
	if !errors.As(err, &schemaErr) {
		t.Fatalf("expected TantivyErrorSchema, got %T (%v)", err, err)
	}
}
