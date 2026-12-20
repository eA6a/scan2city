# Engineering Risk Register

**Project:** Cityscape Master Plan Builder — Engineering Transformation  
**Status:** Living Document (Updated per Milestone)  
**Methodology:** FMEA (Failure Mode Effects Analysis) + Fault Tree Analysis + Risk Matrix  

---

## 1. Risk Assessment Framework

### 1.1 Risk Scoring

| Likelihood | Score | Description |
|------------|-------|-------------|
| Rare | 1 | < 10% chance, unprecedented |
| Unlikely | 2 | 10-30% chance, possible but not expected |
| Possible | 3 | 30-60% chance, could occur |
| Likely | 4 | 60-90% chance, expected to occur |
| Almost Certain | 5 | > 90% chance, will occur |

| Severity | Score | Description |
|----------|-------|-------------|
| Negligible | 1 | Cosmetic, no functional impact |
| Minor | 2 | Workaround exists, minor delay |
| Moderate | 3 | Significant rework, schedule impact |
| Major | 4 | Milestone failure, major architecture change |
| Critical | 5 | Project failure, safety/legal liability |

**Risk Priority Number (RPN) = Likelihood × Severity × Detectability**

| Detectability | Score |
|---------------|-------|
| Very High (automated test catches) | 1 |
| High (code review catches) | 2 |
| Medium (QA testing catches) | 3 |
| Low (production monitoring catches) | 4 |
| Very Low (customer discovers) | 5 |

### 1.2 Risk Matrix

| RPN | Priority | Action |
|-----|----------|--------|
| 1-10 | Low | Monitor, document |
| 11-30 | Medium | Mitigate in current milestone |
| 31-60 | High | Mitigate immediately, escalate |
| 61-100 | Critical | Stop work, immediate resolution |
| 101-125 | Extreme | Architecture review, possible redesign |

---

## 2. Technical Risks (FMEA)

| ID | Component | Failure Mode | Cause | Effect | L | S | D | RPN | Mitigation | Status |
|----|-----------|--------------|-------|--------|---|---|---|-----|------------|--------|
| TR-001 | `engineering-geometry` | Constrained Delaunay fails on complex breaklines | Algorithm limitation, numerical robustness | TIN generation fails, terrain features lost | 4 | 4 | 3 | 48 | Use `triangulation` crate (CGAL); fallback to incremental with R-tree; golden tests for breakline cases | 🔄 Planned M1 |
| TR-002 | `engineering-spatial` | PROJ WASM binary too large (>10MB) | Full PROJ linked, all projections | Slow load, memory pressure, bundle size limit exceeded | 4 | 4 | 2 | 32 | Compile minimal PROJ (TM, UTM, geoid only); use `proj-wasm` npm package; keep Karney TM in Rust | 🔄 Planned M2 |
| TR-003 | `engineering-spatial` | Vertical transformation fails without geoid grid | Missing grid file, wrong format | Elevation errors > 1m, invalid engineering data | 3 | 5 | 2 | 30 | Bundle EGM2008 1° grid; download finer on demand; validate grid on load; clear error messages | 🔄 Planned M2 |
| TR-004 | `engineering-terrain` | TIN interpolation returns NaN outside convex hull | Query point outside TIN domain | Profile/section gaps, volume errors | 3 | 3 | 2 | 18 | Return extrapolation with warning; clamp to boundary; document limitation | 🔄 Planned M3 |
| TR-005 | `engineering-features` | Parcel extraction creates gaps/overlaps | Road centerline topology errors, offset precision | Invalid parcels, legal/engineering issues | 3 | 4 | 3 | 36 | Validate road topology first; use robust offset (clipper2); snap to grid; tolerance-based cleanup | 🔄 Planned M5 |
| TR-006 | `engineering-validation` | Checkpoint comparison gives false pass | Insufficient checkpoints, correlated errors | Invalid data accepted as EngineeringValidated | 2 | 5 | 4 | 40 | Minimum 10 checkpoints; spatial distribution check; chi-square test; independent QA review | 🔄 Planned M6 |
| TR-007 | `wasm-bindings` | WASM memory leak in long-running operations | Unfreed allocations, buffer growth | Browser tab crash, data loss | 2 | 5 | 3 | 30 | Explicit `free()` on all WASM objects; `Drop` implementations; memory profiling in CI | 🔄 Planned M1 |
| TR-008 | `wasm-bindings` | Large geometry transfer causes OOM | JSON serialization of 100k+ points | Browser freeze, crash | 3 | 4 | 2 | 24 | Binary transfer (ArrayBuffer); streaming/chunked; worker offload; quantization | 🔄 Planned M1 |
| TR-009 | `rendering-engine` | wgpu initialization fails on user hardware | Driver bugs, WebGPU not supported | No rendering, fallback to Three.js fails | 3 | 4 | 2 | 24 | Graceful degradation to Three.js; feature detection; clear user messaging | 🔄 Staged M8 |
| TR-010 | `master-plan-core` | Residence count mismatch after geometry changes | Delegation to engineering-geometry breaks catalog | Incorrect HUD, lead data wrong | 2 | 4 | 1 | 8 | Pin tests to `buildings.ts`; integration test on every change; semantic versioning | ✅ Mitigated |
| TR-011 | `geometry-engine` | Polygon area sign error (CW vs CCW) | Shoelace formula assumes orientation | Negative area, incorrect validation | 2 | 3 | 1 | 6 | Explicit orientation check; `abs()` in area; tests for both windings | ✅ Mitigated |
| TR-012 | `mpt-convert` | LiDAR ground classification removes building points | Aggressive filtering parameters | Buildings missing from reconstruction | 3 | 3 | 2 | 18 | Conservative defaults; validation against checkpoints; parameter exposure | ✅ Mitigated |

---

## 3. Architectural Risks (Fault Tree Analysis)

### 3.1 Critical Top Event: **Engineering Data Used for Construction Decisions Without Validation**

```
                                    ┌─────────────────────────────────────┐
                                    │ Engineering data used for           │
                                    │ construction without validation     │
                                    └──────────────┬──────────────────────┘
                                                   │
                    ┌──────────────────────────────┼──────────────────────────────┐
                    │                              │                              │
                    ▼                              ▼                              ▼
         ┌─────────────────────┐          ┌─────────────────────┐          ┌─────────────────────┐
         │ Quality state       │          │ Validation skipped  │          │ Validation false    │
         │ bypassed            │          │ or incomplete       │          │ pass                │
         └──────────┬──────────┘          └──────────┬──────────┘          └──────────┬──────────┘
                    │                              │                              │
        ┌───────────┼───────────┐          ┌────────┼────────┐          ┌───────────┼───────────┐
        │           │           │          │        │        │          │           │           │
        ▼           ▼           ▼          ▼        ▼        ▼          ▼           ▼           ▼
   ┌────────┐ ┌────────┐ ┌────────┐  ┌──────┐ ┌──────┐ ┌──────┐  ┌────────┐ ┌────────┐ ┌────────┐
   │UI allows│ │API allows│ │No state│  │User  │ │Auto  │ │No    │  │Insuff. │ │Correl. │ │Chi-sq  │
   │transition│ │transition│ │machine │ │skips │ │val.  │ │check-│  │check-  │ │errors  │ │ignored │
   │w/o check│ │w/o check│ │enforced│ │step  │ │runs  │ │points│  │points  │ │masked  │ │        │
   └────────┘ └────────┘ └────────┘  └──────┘ └──────┘ └──────┘  └────────┘ └────────┘ └────────┘
```

**Mitigations (Barriers):**
1. **B1** - Quality state machine enforced in Rust (no invalid transitions)
2. **B2** - API requires validation evidence for `EngineeringValidated`
3. **B3** - UI disables "Use for Engineering" until validation complete
4. **B4** - Minimum checkpoint count enforced (configurable, default 10)
5. **B5** - Chi-square test mandatory for validation pass
6. **B6** - Independent QA sign-off required for `EngineeringValidated`

### 3.2 Critical Top Event: **Coordinate Reference System Error Causes Positional Mistake**

```
                                    ┌─────────────────────────────────────┐
                                    │ CRS error causes positional         │
                                    │ mistake > tolerance                 │
                                    └──────────────┬──────────────────────┘
                                                   │
                    ┌──────────────────────────────┼──────────────────────────────┐
                    │                              │                              │
                    ▼                              ▼                              ▼
         ┌─────────────────────┐          ┌─────────────────────┐          ┌─────────────────────┐
         │ Wrong CRS assigned  │          │ Transformation      │          │ Vertical datum      │
         │ to dataset          │          │ error               │          │ error               │
         └──────────┬──────────┘          └──────────┬──────────┘          └──────────┬──────────┘
                    │                              │                              │
        ┌───────────┼───────────┐          ┌────────┼────────┐          ┌───────────┼───────────┐
        │           │           │          │        │        │          │           │           │
        ▼           ▼           ▼          ▼        ▼        ▼          ▼           ▼           ▼
   ┌────────┐ ┌────────┐ ┌────────┐  ┌──────┐ ┌──────┐ ┌──────┐  ┌────────┐ ┌────────┐ ┌────────┐
   │User sets│ │Import   │ │No CRS  │  │PROJ  │ │Grid  │ │WGS84 │  │Geoid   │ │Ellips. │ │Compound│
   │wrong    │ │detects  │ │metadata│  │wrong │ │conv. │ │vs    │  │model   │ │height  │ │CRS     │
   │EPSG    │ │wrong    │ │        │  │params│ │wrong │ │local │  │missing │ │used    │ │split   │
   └────────┘ └────────┘ └────────┘  └──────┘ └──────┘ └──────┘  └────────┘ └────────┘ └────────┘
```

**Mitigations:**
1. **B1** - CRS detection from file metadata (WKT, GeoTIFF keys, LAS VLRs)
2. **B2** - Mandatory CRS on import; no "assume WGS84" default
3. **B3** - Transformation metadata logged (method, accuracy, area of use)
4. **B4** - Grid convergence displayed in UI for all projected coordinates
5. **B5** - Vertical CRS and geoid model required for elevation data
6. **B6** - Compound CRS split validation (horizontal + vertical)

---

## 4. Schedule & Resource Risks

| ID | Risk | Likelihood | Impact | Mitigation | Owner |
|----|------|------------|--------|------------|-------|
| SR-001 | Constrained Delaunay takes longer than estimated | 4 | 3 | Spike in M1 week 1; fallback to `triangulation` crate; timebox 2 weeks | Geometry Engineer |
| SR-002 | PROJ WASM integration blocks M2 | 3 | 4 | Parallel path: native addon for Node, WASM for browser; minimal PROJ build | WASM Engineer |
| SR-003 | Key engineer unavailable (bus factor) | 2 | 5 | Cross-training; documented architecture; pair programming | Principal Architect |
| SR-004 | Scope creep in M4 (CAD tools) | 4 | 3 | Strict milestone scope; defer advanced constraints to M5; MVP first | PM |
| SR-005 | Performance targets not met in WASM | 3 | 3 | Early benchmarking (M1); optimization sprint per milestone; binary transfer | WASM Engineer |
| SR-006 | Golden dataset creation delays testing | 2 | 2 | Generate in parallel with implementation; automate | QA Engineer |
| SR-007 | Third-party crate breaking changes | 3 | 3 | Pin versions; `cargo update` policy; vendor critical deps | Rust Engineer |
| SR-008 | Browser WebGPU support variability | 3 | 2 | Three.js fallback always maintained; feature detection | Rendering Engineer |

---

## 5. Quality & Compliance Risks

| ID | Risk | Likelihood | Impact | Mitigation | Standard |
|----|------|------------|--------|------------|----------|
| QR-001 | ASPRS compliance not achieved | 3 | 4 | Early alignment with ASPRS 2014; golden tests from ASPRS datasets | ASPRS |
| QR-002 | ISO 19157 metadata incomplete | 2 | 3 | Metadata schema from ISO 19157; validation on export | ISO 19157 |
| QR-003 | Client acceptance criteria not met | 3 | 5 | Criteria defined in M0; tracked per milestone; early client review | Contract |
| QR-004 | Legal liability from invalid engineering data | 1 | 5 | Quality gates; disclaimers; professional liability insurance | Legal |
| QR-005 | Data privacy (survey points with PII) | 2 | 3 | Anonymize control points; no PII in engineering features | GDPR/PDPL |

---

## 6. Dependency Risks

| Dependency | Risk | Mitigation |
|------------|------|------------|
| `proj` crate | WASM compilation fails, API changes | Pin version; vendor if critical; minimal build |
| `geo` / `geo-types` | Breaking changes in 0.34+ | Pin to 0.33; test on update |
| `rstar` | R-tree performance regression | Benchmark on update; alternative `kdtree` |
| `clipper2` | Boolean ops robustness | Golden tests; integer coordinate scaling |
| `triangulation` (CGAL) | License (LGPL), build complexity | Evaluate `delaunay` + constraints first |
| `las` | LAS 1.4 support, LAZ decompression | Test with sample files; fallback to `laz-rs` |
| `ifc` | IFC4 vs IFC2x3, schema complexity | Subset implementation; use `ifc-rs` |
| `wgpu` | WebGPU API changes, driver bugs | Abstract renderer; Three.js fallback |
| `wasm-bindgen` | Version mismatch, wasm-opt issues | Pin versions; test WASM build in CI |
| `vitest` / `playwright` | Test framework updates | Lock versions; update quarterly |

---

## 7. Risk Monitoring & Reporting

### 7.1 Risk Dashboard (Per Milestone)

| Metric | Target | Reporting |
|--------|--------|-----------|
| Open Critical/High risks | 0 | Weekly standup |
| Risks mitigated this sprint | ≥ 2 | Sprint review |
| New risks identified | Tracked | Retrospective |
| RPN reduction | > 20% per milestone | Milestone report |

### 7.2 Risk Review Cadence

| Review | Frequency | Participants | Output |
|--------|-----------|--------------|--------|
| Daily Standup | Daily | Team | Blockers, new risks |
| Sprint Planning | Bi-weekly | PM, Leads | Risk mitigation tasks |
| Milestone Review | Per milestone | All stakeholders | Risk register update |
| Architecture Review | Quarterly | Principal Architect, Leads | Strategic risks |
| Client Review | Per milestone | Client, PM | Compliance risks |

### 7.3 Escalation Path

```
Risk Identified
      │
      ▼
┌─────────────┐
│ RPN ≤ 10?   │──Yes──▶ Log, monitor
└──────┬──────┘
       │ No
       ▼
┌─────────────┐
│ RPN ≤ 30?   │──Yes──▶ Team mitigates in sprint
└──────┬──────┘
       │ No
       ▼
┌─────────────┐
│ RPN ≤ 60?   │──Yes──▶ PM escalates, dedicated mitigation sprint
└──────┬──────┘
       │ No
       ▼
┌─────────────┐
│ RPN ≤ 100?  │──Yes──▶ Principal Architect decides: redesign/defer
└──────┬──────┘
       │ No
       ▼
   EXTREME
   Stop work, executive review, possible project redirect
```

---

## 8. Risk Register Summary (Top 15 by RPN)

| Rank | ID | Description | RPN | Status | Target Resolution |
|------|----|-------------|-----|--------|-------------------|
| 1 | TR-001 | Constrained Delaunay failure | 48 | 🔄 Planned M1 | M1 Week 3 |
| 2 | TR-006 | False validation pass | 40 | 🔄 Planned M6 | M6 Week 2 |
| 3 | TR-002 | PROJ WASM size | 32 | 🔄 Planned M2 | M2 Week 2 |
| 4 | TR-003 | Vertical transformation failure | 30 | 🔄 Planned M2 | M2 Week 3 |
| 5 | TR-007 | WASM memory leak | 30 | 🔄 Planned M1 | M1 Week 2 |
| 6 | TR-005 | Parcel topology errors | 36 | 🔄 Planned M5 | M5 Week 2 |
| 7 | TR-008 | Large geometry OOM | 24 | 🔄 Planned M1 | M1 Week 4 |
| 8 | TR-009 | wgpu init failure | 24 | 🔄 Staged M8 | M8 Stage S1 |
| 9 | TR-004 | TIN extrapolation NaN | 18 | 🔄 Planned M3 | M3 Week 2 |
| 10 | TR-012 | LiDAR classification removes buildings | 18 | ✅ Mitigated | — |
| 11 | SR-001 | Delaunay schedule slip | 12 | 🔄 Planned M1 | M1 Week 1 |
| 12 | SR-002 | PROJ blocks M2 | 12 | 🔄 Planned M2 | M2 Week 1 |
| 13 | QR-001 | ASPRS compliance | 12 | 🔄 Planned M6 | M6 Week 3 |
| 14 | QR-003 | Client criteria | 15 | 🔄 Planned M0 | M0 Complete |
| 15 | SR-003 | Bus factor | 10 | 🔄 Ongoing | Continuous |

---

## 9. Failure Injection Test Plan (From Test Plan)

| Injection | Target | Expected Behavior | Verification |
|-----------|--------|-------------------|--------------|
| Missing CRS on import | `engineering-io` | Block import, clear error | E2E test |
| Invalid WKT | `engineering-spatial` | Parse error, fallback to EPSG | Unit test |
| Corrupted geoid grid | Vertical transformer | Graceful error, use ellipsoidal | Integration test |
| 100k point geometry to WASM | `wasm-bindings` | Binary transfer, < 500ms | Performance test |
| Worker kill during triangulation | `geometry.worker` | Clean cancellation, no leak | Fault injection test |
| Chi-square test disabled | `engineering-validation` | Validation fails, audit log | Unit test |
| Quality state bypass attempt | `engineering-geometry` | Transition rejected, error | Unit test |
| Three.js → wgpu fallback | `rendering-engine` | Seamless, no visual diff | E2E test |

---

## 10. Risk Retirement Criteria

A risk is **retired** when:
1. **Mitigation implemented** and verified in code
2. **Tests pass** covering the failure mode
3. **No occurrence** in 3 consecutive milestones
4. **Stakeholder sign-off** (for Critical/High)

| ID | Retirement Evidence Required |
|----|------------------------------|
| TR-001 | Constrained Delaunay tests pass for 10 golden breakline cases |
| TR-002 | PROJ WASM < 5MB gzipped, all projections work |
| TR-003 | Vertical transformation works with/without geoid grid |
| TR-006 | Checkpoint comparison detects injected errors (mutation testing) |
| TR-007 | WASM memory stable over 1 hour continuous operation |

---

*End of Engineering Risk Register Document*