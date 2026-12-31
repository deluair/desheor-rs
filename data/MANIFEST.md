# CMS hospital reports, FY2024

**VERIFIED 2026-12-31.** The [CMS Hospital Provider Cost Report](https://data.cms.gov/provider-compliance/cost-reports/hospital-provider-cost-report) entry for 2024 in the [CMS catalog](https://data.cms.gov/data.json) lists a modification date of 2026-10-05. The [2024 distribution](https://data.cms.gov/sites/default/files/2026-10/46b1f5a0-a9dd-4431-beee-2ee7194b4135/CostReport_2024_Final.csv) is the primary source. Counts exclude header rows. SHA-256 covers the file bytes, including line endings.

| File | Rows | Columns | SHA-256 |
|---|---:|---:|---|
| CMS `CostReport_2024_Final.csv` | 6,109 | 117 | `bde32414133a7b4ae0bb092654f805ad9d20335764cb4f91feeb4ca129c4e782` |
| Staged `/tmp/sota-data/cms_hcris_fy2024_sth.csv` | 2,977 | 18 | `610e1b61c4cbe36a2cca7e1cf853f60874140638bb40924c62bf0945a63dcdf3` |
| Committed [cms_hcris_fy2024_sth.csv](cms_hcris_fy2024_sth.csv) | 2,977 | 9 | `26548af923cd5987f190408d0a539515859d7cd019641098fd42b21a74319240` |

The staged file defines the ordered report IDs. All matched CMS on report number, provider, state, beds, discharges, inpatient days, total costs and outpatient charges. Each matched row has CMS facility type `STH`. The committed projection uses CMS strings in that order, adding inpatient charges from CMS and preserving leading zeros in provider IDs. CSV uses UTF-8 and LF line endings. To reproduce the projection, select the report IDs in the committed file from the distribution in file order and use these fields.

| Column | CMS field | Unit |
|---|---|---|
| rpt_rec_num | rpt_rec_num | Report identifier |
| provider_ccn | Provider CCN | Text identifier |
| state | State Code | Postal code |
| beds | Number of Beds | Beds |
| discharges | Total Discharges (V + XVIII + XIX + Unknown) | Discharges |
| ip_days | Total Days (V + XVIII + XIX + Unknown) | Days |
| total_costs | Total Costs | USD |
| inpatient_charges | Inpatient Total Charges | USD |
| outpatient_charges | Outpatient Total Charges | USD |

**COULD NOT CONFIRM** the original staging filters beyond the observed report IDs. Treat this as a selected cohort. Neither report duration nor staffing is standardized. CMS reports aggregate activity. Admission timestamps, service durations, waits, utilities and incremental capacity costs are absent.
