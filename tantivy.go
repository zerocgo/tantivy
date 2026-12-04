package tantivy

// TextField returns a stored, full-text indexed FieldSpec using the default tokenizer.
func TextField(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeText,
		Tokenizer: TokenizerKindDefault,
		Stored:    true,
		Indexed:   true,
	}
}

// CjkTextField returns a stored, full-text indexed FieldSpec using the pure-Rust CJK bigram tokenizer.
func CjkTextField(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeText,
		Tokenizer: TokenizerKindCjkBigram,
		Stored:    true,
		Indexed:   true,
	}
}

// StringField returns a stored, exact-match indexed FieldSpec.
func StringField(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeString,
		Tokenizer: TokenizerKindRaw,
		Stored:    true,
		Indexed:   true,
	}
}

// U64Field returns a stored, indexed, fast u64 FieldSpec.
func U64Field(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeU64,
		Stored:    true,
		Indexed:   true,
		Fast:      true,
	}
}

// I64Field returns a stored, indexed, fast i64 FieldSpec.
func I64Field(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeI64,
		Stored:    true,
		Indexed:   true,
		Fast:      true,
	}
}

// F64Field returns a stored, indexed, fast f64 FieldSpec.
func F64Field(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeF64,
		Stored:    true,
		Indexed:   true,
		Fast:      true,
	}
}

// DateField returns a stored, indexed, fast Date (Unix timestamp seconds) FieldSpec.
func DateField(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeDate,
		Stored:    true,
		Indexed:   true,
		Fast:      true,
	}
}

// BytesField returns a stored, indexed, fast Bytes FieldSpec.
func BytesField(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeBytes,
		Stored:    true,
		Indexed:   true,
		Fast:      true,
	}
}

// FacetField returns a stored, indexed, fast hierarchical Facet FieldSpec.
func FacetField(name string) FieldSpec {
	return FieldSpec{
		Name:      name,
		FieldType: FieldTypeFacet,
		Stored:    true,
		Indexed:   true,
		Fast:      true,
	}
}

// DefaultSearchOptions returns SearchOptions configured with limit and default highlight length.
func DefaultSearchOptions(limit uint) SearchOptions {
	return SearchOptions{
		Limit:             limit,
		HighlightMaxChars: 150,
	}
}

// TextEntry creates a text FieldEntry for indexing documents.
func TextEntry(field, v string) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueText{Value: v},
	}
}

// U64Entry creates a u64 FieldEntry for indexing documents.
func U64Entry(field string, v uint64) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueU64{Value: v},
	}
}

// I64Entry creates an i64 FieldEntry for indexing documents.
func I64Entry(field string, v int64) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueI64{Value: v},
	}
}

// F64Entry creates an f64 FieldEntry for indexing documents.
func F64Entry(field string, v float64) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueF64{Value: v},
	}
}

// DateEntry creates a Unix timestamp (seconds) Date FieldEntry for indexing documents.
func DateEntry(field string, unixSeconds int64) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueDate{Value: unixSeconds},
	}
}

// BytesEntry creates a binary Bytes FieldEntry for indexing documents.
func BytesEntry(field string, v []byte) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueBytes{Value: v},
	}
}

// FacetEntry creates a hierarchical Facet FieldEntry (e.g. "/category/rust") for indexing documents.
func FacetEntry(field, path string) FieldEntry {
	return FieldEntry{
		Field: field,
		Value: ValueFacet{Value: path},
	}
}

// Text returns the first stored text value for field.
func (h SearchHit) Text(field string) (string, bool) {
	for _, entry := range h.Fields {
		if entry.Field == field {
			if v, ok := entry.Value.(ValueText); ok {
				return v.Value, true
			}
		}
	}
	return "", false
}

// U64 returns the first stored u64 value for field.
func (h SearchHit) U64(field string) (uint64, bool) {
	for _, entry := range h.Fields {
		if entry.Field == field {
			if v, ok := entry.Value.(ValueU64); ok {
				return v.Value, true
			}
		}
	}
	return 0, false
}

// I64 returns the first stored i64 value for field.
func (h SearchHit) I64(field string) (int64, bool) {
	for _, entry := range h.Fields {
		if entry.Field == field {
			if v, ok := entry.Value.(ValueI64); ok {
				return v.Value, true
			}
		}
	}
	return 0, false
}

// F64 returns the first stored f64 value for field.
func (h SearchHit) F64(field string) (float64, bool) {
	for _, entry := range h.Fields {
		if entry.Field == field {
			if v, ok := entry.Value.(ValueF64); ok {
				return v.Value, true
			}
		}
	}
	return 0, false
}

// Date returns the first stored Date value (Unix timestamp seconds) for field.
func (h SearchHit) Date(field string) (int64, bool) {
	for _, entry := range h.Fields {
		if entry.Field == field {
			if v, ok := entry.Value.(ValueDate); ok {
				return v.Value, true
			}
		}
	}
	return 0, false
}

// Bytes returns the first stored Bytes value for field.
func (h SearchHit) Bytes(field string) ([]byte, bool) {
	for _, entry := range h.Fields {
		if entry.Field == field {
			if v, ok := entry.Value.(ValueBytes); ok {
				return v.Value, true
			}
		}
	}
	return nil, false
}

// Facet returns the first stored Facet path for field.
func (h SearchHit) Facet(field string) (string, bool) {
	for _, entry := range h.Fields {
		if entry.Field == field {
			if v, ok := entry.Value.(ValueFacet); ok {
				return v.Value, true
			}
		}
	}
	return "", false
}
