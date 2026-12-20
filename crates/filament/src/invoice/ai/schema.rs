//! What a model is asked, and the shape it answers in: a JSON schema every provider's structured
//! output takes, with every field required and a missing value `null`.

use serde_json::Value;
use serde_json::json;

/// What the model is told before the file.
pub const INSTRUCTIONS: &str = "You read a purchase from an invoice, receipt, order email, order \
page or a photo of one, for a 3D printing workshop's filament inventory. Answer only with what \
the file shows; never guess. Set purchase to false when the file shows no purchase. Give one line \
for each item bought, filament or not, with its quantity and its total after discounts, before \
tax and shipping, as a number without a currency sign. A free gift has gift true and total 0. \
For a filament line, give the brand, the product (such as PLA Basic), the color's name and the \
maker's color code when the file shows them apart from the product, whether it was bought as a \
spool, a cardboard spool or a refill, the filament on one spool in grams, how many spools one of \
the line holds, and bundle true for a bundle whose colors the file does not name. Use null for \
anything the file does not show. Dates are YYYY-MM-DD; the currency is its ISO 4217 code.";

/// The answer's JSON schema.
pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["purchase", "seller", "order_number", "order_date", "invoice_date",
                     "currency", "lines"],
        "properties": {
            "purchase": { "type": "boolean" },
            "seller": nullable("string"),
            "order_number": nullable("string"),
            "order_date": nullable("string"),
            "invoice_date": nullable("string"),
            "currency": nullable("string"),
            "lines": { "type": "array", "items": line() },
        },
    })
}

fn line() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["name", "detail", "sku", "quantity", "total", "gift", "filament"],
        "properties": {
            "name": { "type": "string" },
            "detail": nullable("string"),
            "sku": nullable("string"),
            "quantity": { "type": "integer" },
            "total": { "type": "number" },
            "gift": { "type": "boolean" },
            "filament": {
                "anyOf": [filament(), { "type": "null" }],
            },
        },
    })
}

fn filament() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["brand", "product", "color", "code", "bought_as", "net_grams", "pack",
                     "bundle"],
        "properties": {
            "brand": { "type": "string" },
            "product": { "type": "string" },
            "color": nullable("string"),
            "code": nullable("string"),
            "bought_as": {
                "type": ["string", "null"],
                "enum": ["spool", "cardboard", "refill", null],
            },
            "net_grams": nullable("number"),
            "pack": nullable("integer"),
            "bundle": { "type": "boolean" },
        },
    })
}

fn nullable(kind: &str) -> Value {
    json!({ "type": [kind, "null"] })
}
