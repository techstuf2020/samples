# research.json format

One JSON object holding the **complete current state** of the research (not only this week's
changes). Last week's snapshot is the starting point: update it in place. The service stores
every week as a separate dated snapshot, so history is never lost even when you change a value.

Rules that the service enforces (a file that breaks them is sent back to you with the errors):

- Every `key` is a stable lowercase slug (`a-z`, `0-9`, `-`). Reuse the same key for the same
  thing every week, otherwise its history breaks. Never rename a key.
- Keys referenced elsewhere (`cluster`, `companies`, `clusters`, `linked_projects`, `area`) must
  exist in the matching list.
- Every item has `sources`: at least one `http(s)` URL that supports it. Social media and
  promotional posts are leads, not sources.
- Numbers you cannot source are `null`, never guessed. Say what is missing in `data_gaps`.
- Dates are `YYYY-MM-DD` (use the 1st of the month if only the month is known, and say so in
  the note).
- `basis` fields say what a number is: `"reported"` (stated by an official or company source),
  `"estimate"` (your calculation or a third-party estimate; explain in the note).
- Stop tracking an item only by setting its `status` (`cancelled`, `relocated`), never by
  deleting it. Deleted items are flagged as MISSING.

```jsonc
{
  "week_ending": "2026-12-06",            // the Sunday of this run
  "top_changes": [                        // up to 5, most important first
    { "text": "One-sentence change", "sources": ["https://..."] }
  ],

  "projects": [{
    "key": "acme-solar-cells-naidupeta",
    "name": "Acme 4 GW solar cell plant",
    "sector": "Renewable energy",         // broad sector
    "industry": "Solar manufacturing",    // narrower industry
    "cluster": "tirupati-nellore-electronics-energy",   // key in clusters[]
    "district": "Tirupati",
    "investment_inr_cr": 5000,            // null if unknown
    "investment_basis": "reported",       // reported | estimate
    "jobs": 3000,                         // null if unknown
    "stage": 3,                           // highest verified ladder stage, 1-8 (see below)
    "status": "active",                   // active | stalled | slipped | cancelled | relocated
    "mou": {                              // null if there is no MOU
      "signed_date": "2025-11-15",
      "signed_with": "AP Economic Development Board",
      "value_inr_cr": 5000
    },
    "ladder": [                           // every step reached, with date and evidence
      { "stage": 1, "date": "2025-10-02", "source": "https://...", "note": "" },
      { "stage": 2, "date": "2025-11-15", "source": "https://...", "note": "" },
      { "stage": 3, "date": "2026-02-10", "source": "https://...", "note": "SIPB approval" }
    ],
    "companies": [ { "key": "acme-solar", "role": "developer" } ],   // keys in companies[]
    "notes": "Facts first. Mark estimates and opinions as such.",
    "sources": ["https://..."]
  }],

  "companies": [{
    "key": "acme-solar",
    "name": "Acme Solar Holdings Ltd",
    "parent_group": "Acme Group",          // null if none
    "listed": true,
    "exchange": "NSE",                    // NSE | BSE | NSE,BSE | null when unlisted
    "ticker": "ACMESOLAR",                // null when unlisted
    "sector": "Renewable energy",
    "materiality": "high",                // high | medium | low | unknown: AP project vs total business
    "materiality_note": "AP plant is ~40% of planned capacity",
    "financial_health": "Short factual note: revenue, debt, recent results, with period",
    "listed_beneficiaries": [             // for unlisted companies: listed parents/suppliers/partners
      { "name": "Example Ltd", "ticker": "EXAMPLE", "relation": "parent" }
    ],
    "sources": ["https://..."]
  }],

  "clusters": [{
    "key": "tirupati-nellore-electronics-energy",
    "name": "Tirupati-Nellore electronics and energy",
    "districts": ["Tirupati", "Nellore"],
    "sectors": ["Electronics", "Renewable energy"],
    "scores": {                           // each 0-10 with a reason; 10 = most favourable
      "global_demand":      { "score": 8, "reason": "..." },
      "competition":        { "score": 5, "reason": "10 = little competition" },
      "committed_money":    { "score": 6, "reason": "..." },
      "execution":          { "score": 4, "reason": "only verified ladder progress counts" },
      "infrastructure":     { "score": 6, "reason": "..." },
      "policy_continuity":  { "score": 7, "reason": "10 = very likely to survive a change of government" }
    },
    "policy_continuity_risk_pct": 30,     // 0-100, chance the cluster stalls after a change of government
    "verdict": "Promising",               // Strong | Promising | Speculative | Avoid
    "verdict_reason": "...",
    "sources": ["https://..."]
  }],

  "infrastructure": [{
    "key": "chennai-bengaluru-expressway-ap",
    "name": "Chennai-Bengaluru Expressway (AP section)",
    "type": "highway",                    // highway | port | airport | rail | power | water | corridor | other
    "clusters": ["tirupati-nellore-electronics-energy"],
    "district": "Chittoor",
    "status": "under construction",       // free text, factual
    "progress_pct": 70,                   // null if not reported
    "expected_completion": "2027-03",     // as reported, or null
    "notes": "",
    "sources": ["https://..."]
  }],

  "land": [{
    "key": "naidupeta-industrial-fringe",  // the area; stable across weeks
    "area": "Naidupeta (industrial fringe)",
    "district": "Tirupati",
    "cluster": "tirupati-nellore-electronics-energy",
    "property_type": "plot",              // agricultural | plot | commercial  (never flats)
    "unit": "sq_yd",                      // sq_yd | acre
    "registration_value_inr": 4500,       // govt market value per unit (IGRS), null if unknown
    "market_price_low_inr": 9000,         // observed asking/transaction range per unit, null if unknown
    "market_price_high_inr": 12000,
    "price_basis": "listing",             // registry | listing | news | estimate
    "overpriced": "unclear",              // yes | no | unclear
    "legal_risks": ["land pooling dispute in nearby villages"],
    "risk_pct": 45,                       // 0-100
    "confidence": "medium",               // low | medium | high
    "notes": "",
    "sources": ["https://..."]
  }],

  "ideas": [{                             // the recommendation set for this week
    "kind": "stock",                      // stock | land
    "bucket": "steady",                   // steady (the ~80%) | higher_risk (the ~20%)
    "name": "Acme Solar Holdings",
    "ticker": "ACMESOLAR",                // stock ideas: required. land ideas: null
    "area": null,                         // land ideas: key in land[]. stock ideas: null
    "thesis": "Opinion: why, in 1-3 sentences. Facts it rests on are in the linked items.",
    "risk_pct": 35,
    "confidence": "medium",
    "linked_projects": ["acme-solar-cells-naidupeta"],
    "sources": ["https://..."]
  }],

  "data_gaps": ["What you looked for and could not find or verify"]
}
```

## Verification ladder stages

1 Announced · 2 MOU signed · 3 Approved by state cabinet / SIPB · 4 Land allotted ·
5 Environmental and other clearances · 6 Groundbreaking / construction started ·
7 Partially operational · 8 Fully operational

`stage` is the highest stage with evidence. Steps can be skipped when evidence for a later
step exists. If a project moved backwards, lower `stage`, set `status` to `slipped` and explain
in `notes`. The service flags STALLED itself when a project at stages 2-7 shows no ladder step
for 6 months, and compares every project with last week to flag NEW, PROGRESSED, SLIPPED and
MISSING.
