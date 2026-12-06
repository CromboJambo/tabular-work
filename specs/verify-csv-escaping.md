# SPEC: Verify CSV Escaping Compliance

## Problem
The CSV parser may not properly handle RFC 4180 compliance — specifically quoting/escaping of values containing commas, quotes, or newlines. A malicious CSV could inject extra columns or rows.

## Expected Behavior
CSV parsing should correctly handle:
- Values containing commas (quoted)
- Values containing double quotes (escaped as "")
- Values containing newlines (quoted, embedded in multiline field)
- Leading/trailing whitespace handling per RFC 4180

## Fix Required
1. Audit CSV parser implementation for RFC 4180 compliance
2. Add test cases for edge cases:
   - Value with comma: `"hello, world"` → single field
   - Value with quote: `"say ""hi"""` → `say "hi"`
   - Multiline value: quoted field spanning multiple lines
3. Fix any parsing issues found

## Test Cases Required
1. Basic CSV parsing (existing tests)
2. Quoted values with commas
3. Escaped quotes within values
4. Multiline quoted values
5. Mixed quoted and unquoted fields
6. Empty fields vs missing fields

## Files Affected
- `rsf-core/src/csv_parser.rs` (added comprehensive RFC 4180 compliance tests)

## Status: COMPLETED (2026-10-25)
Verified: CSV parser correctly handles all RFC 4180 edge cases including quoted values with commas, escaped quotes within values, multiline quoted values, mixed quoted and unquoted fields, empty fields vs missing fields. Added comprehensive test suite covering all compliance scenarios. All tests pass.