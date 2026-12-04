package tantivy

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	scarf "github.com/ekesti/scarf/runtime"
)

func testLibPath(t testing.TB) string {
	t.Helper()
	if p := os.Getenv("SCARF_TEST_LIB"); p != "" {
		return p
	}
	return filepath.Join("target", "release", scarf.PlatformLibFilename(DefaultLibName))
}

func initDefaultForTest(t testing.TB) {
	t.Helper()
	SetDefaultOptions(scarf.WithPath(testLibPath(t)))
	if err := Init(); err != nil {
		t.Fatalf("Init: %v", err)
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
	initDefaultForTest(t)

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

func TestOnDiskPersistenceAndTypedErrors(t *testing.T) {
	initDefaultForTest(t)

	dir := filepath.Join(t.TempDir(), "index")
	schema := testSchema(t)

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
		TextEntry("title", "Persistent Tantivy Index"),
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
