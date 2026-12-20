# Engineering QA/QC Strategy

**Project:** Cityscape Master Plan Builder — Engineering Transformation  
**Status:** Design Document (Pre-Implementation)  
**Based On:** All preceding architecture documents  

---

## 1. Quality Management Framework

### 1.1 Quality Principles

| Principle | Application |
|-----------|-------------|
| **Traceability** | Every engineering output traces to source data, algorithm, parameters, operator, timestamp |
| **Validation Before Use** | No geometry used for engineering decisions without validation evidence |
| **Independent Verification** | Checkpoints independent of control points used in adjustment |
| **Documented Uncertainty** | Every measurement/calculation has documented uncertainty (RMSE, confidence) |
| **Standard Compliance** | ASPRS, NMAS, ISO 19157, client specifications |
| **Continuous Monitoring** | Automated validation on every data change |

### 1.2 Quality Levels (Recap)

| Level | Code | Use Case | Validation Required |
|-------|------|----------|---------------------|
| Visualization Only | VO | Rendering, presentation | None (visual review) |
| Analytical | AN | Planning, analysis, design | Mathematical validity |
| Engineering Pending Validation | EP | Survey data imported | Checkpoint comparison pending |
| Engineering Validated | EV | Construction, legal, delivery | Full QA/QC passed |
| Rejected | RJ | Failed validation | Correction required |

---

## 2. Geometry Validation

### 2.1 Validation Rules (VR-001 to VR-017)

| Rule ID | Rule Name | Applies To | Check | Severity | Standard Reference |
|---------|-----------|------------|-------|----------|-------------------|
| VR-001 | CRS Reference | All features | Valid CrsRef present | Error | ISO 19111 |
| VR-002 | Accuracy Metadata | EP, EV | AccuracyMetadata populated with source | Error | ISO 19157 |
| VR-003 | Validation Evidence | EV | Validation date, control pts, check pts | Error | ASPRS 2014 |
| VR-004 | Finite Coordinates | All geometries | No NaN, Inf, out-of-bounds | Error | — |
| VR-005 | Polygon Topology | Polygons | CCW exterior, CW holes, closed rings | Error | OGC Simple Features |
| VR-006 | Self-Intersection | Polygons, Lines | No self-intersections | Error | OGC Simple Features |
| VR-007 | Duplicate Vertices | Polygons, Lines | No consecutive duplicates | Warning | — |
| VR-008 | TIN Orientation | TIN | All triangles CCW from above | Error | — |
| VR-009 | Degenerate Triangles | TIN | Area > tolerance (1e-9 m²) | Error | — |
| VR-010 | Sliver Triangles | TIN | Aspect ratio < 10 | Warning | — |
| VR-011 | Breakline Vertices | Breaklines | Vertices exist in TIN | Error | — |
| VR-012 | Road Elevation | RoadCenterline | Monotonic or vertical curves | Error | LandXML |
| VR-013 | Minimum Area | BuildingFootprint | Area > 1 m² | Warning | — |
| VR-014 | Control Point RMSE | ControlPoint | Horizontal & vertical RMSE present | Error | — |
| VR-015 | Checkpoint Accuracy | CheckPoint | Better than control points | Error | — |
| VR-016 | Terrain Vertical CRS | TerrainModel | Vertical CRS + geoid model | Error | — |
| VR-017 | Provenance Complete | All features | Source, algorithm, timestamp | Error | ISO 19115 |

### 2.2 Validation Engine

```rust
// engineering-validation/src/validator.rs

pub struct GeometryValidator {
    rules: Vec<Box<dyn ValidationRule>>,
    tolerance: f64,
    strict_mode: bool,
}

impl GeometryValidator {
    pub fn validate<T: EngineeringGeometry>(&self, geometry: &T) -> ValidationResult {
        let mut result = ValidationResult::default();
        
        // Run all applicable rules
        for rule in &self.rules {
            if rule.applies_to(geometry) {
                let rule_result = rule.check(geometry, self.tolerance);
                result.merge(rule_result);
            }
        }
        
        // Quality-specific checks
        self.check_quality_requirements(geometry, &mut result);
        
        result
    }
    
    pub fn validate_batch<T: EngineeringGeometry>(&self, geometries: &[T]) -> BatchValidationResult {
        // Parallel validation with progress reporting
    }
}

pub trait ValidationRule: Send + Sync {
    fn code(&self) -> &'static str;
    fn applies_to<T: EngineeringGeometry>(&self, geometry: &T) -> bool;
    fn check<T: EngineeringGeometry>(&self, geometry: &T, tolerance: f64) -> ValidationResult;
}
```

### 2.3 Validation on Import/Export

| Operation | Validation Trigger | Blocking |
|-----------|-------------------|----------|
| Import GeoJSON | All VR rules | Yes (errors block import) |
| Import DXF | VR-001, VR-004, VR-005, VR-006 | Yes |
| Import LandXML | VR-001, VR-004, VR-005, VR-006, VR-012 | Yes |
| Import LAS | VR-001, VR-004, VR-016 | Yes |
| Export any format | All VR rules | Warning only (log) |
| Project save | All VR rules for modified features | Warning only |
| Feature edit | Incremental (modified + affected) | Real-time feedback |

---

## 3. Survey Accuracy Validation

### 3.1 Checkpoint Comparison Protocol

```rust
// engineering-validation/src/checkpoint.rs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckpointComparison {
    pub project_id: FeatureId,
    pub comparison_date: DateTime<Utc>,
    pub control_points_used: Vec<FeatureId>,
    pub check_points_used: Vec<FeatureId>,
    pub results: Vec<CheckpointResult>,
    pub statistics: CheckpointStatistics,
    pub overall_pass: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckpointResult {
    pub checkpoint_id: FeatureId,
    pub name: String,
    pub control_coordinate: EngineeringPoint3D,
    pub check_coordinate: EngineeringPoint3D,
    pub residuals: Residuals3D,
    pub standardized_residuals: StandardizedResiduals,
    pub outlier: bool,
    pub pass: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Residuals3D {
    pub dx: f64,      // Easting difference (m)
    pub dy: f64,      // Northing difference (m)
    pub dz: f64,      // Elevation difference (m)
    pub horizontal: f64, // sqrt(dx² + dy²)
    pub vertical: f64,   // |dz|
    pub radial: f64,     // sqrt(dx² + dy² + dz²)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandardizedResiduals {
    pub dx: f64,  // Residual / horizontal_accuracy
    pub dy: f64,
    pub dz: f64,  // Residual / vertical_accuracy
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckpointStatistics {
    pub count: usize,
    pub horizontal_rmse: f64,
    pub vertical_rmse: f64,
    pub radial_rmse: f64,
    pub horizontal_mae: f64,
    pub vertical_mae: f64,
    pub radial_mae: f64,
    pub horizontal_max: f64,
    pub vertical_max: f64,
    pub radial_max: f64,
    pub horizontal_95: f64,  // 95th percentile
    pub vertical_95: f64,
    pub radial_95: f64,
    pub mean_dx: f64,
    pub mean_dy: f64,
    pub mean_dz: f64,
    pub std_dx: f64,
    pub std_dy: f64,
    pub std_dz: f64,
    pub outlier_count: usize,
    pub outlier_percentage: f64,
    pub chi_square_test: ChiSquareTest,
}
```

### 3.2 Acceptance Criteria (Configurable per Project)

```yaml
# Example: project-acceptance-criteria.yaml
project: "Riyadh Master Plan Phase 1"
version: "1.0"
date: "2024-01-15"
approved_by: "Survey Manager"

criteria:
  # Horizontal accuracy (ASPRS Class 1 equivalent)
  - id: "H-RMSE"
    metric: "horizontal_rmse"
    threshold: 0.05  # 5 cm
    type: "LessThanOrEqual"
    mandatory: true
    reference: "ASPRS 2014 Class 1"
    
  - id: "H-MAX"
    metric: "horizontal_max"
    threshold: 0.15  # 15 cm
    type: "LessThanOrEqual"
    mandatory: true
    reference: "Client Spec v2.1"
    
  # Vertical accuracy
  - id: "V-RMSE"
    metric: "vertical_rmse"
    threshold: 0.03  # 3 cm
    type: "LessThanOrEqual"
    mandatory: true
    reference: "ASPRS 2014 Class 1"
    
  - id: "V-MAX"
    metric: "vertical_max"
    threshold: 0.10  # 10 cm
    type: "LessThanOrEqual"
    mandatory: true
    reference: "Client Spec v2.1"
    
  # Outlier control
  - id: "OUTLIER-PCT"
    metric: "outlier_percentage"
    threshold: 5.0  # %
    type: "LessThanOrEqual"
    mandatory: true
    reference: "ISO 19157"
    
  # Statistical test
  - id: "CHI-SQUARE"
    metric: "chi_square_passed"
    threshold: true
    type: "Equal"
    mandatory: true
    reference: "Least Squares Theory"
    
  # Geometry validation
  - id: "GEOM-VALID"
    metric: "geometry_validation_pass_rate"
    threshold: 100.0  # %
    type: "GreaterThanOrEqual"
    mandatory: true
    reference: "Internal"
```

### 3.3 Formulas (Documented in Every Report)

| Metric | Formula | Description |
|--------|---------|-------------|
| **Horizontal RMSE** | √(Σ(dx² + dy²) / n) | Root mean square horizontal error |
| **Vertical RMSE** | √(Σ(dz²) / n) | Root mean square vertical error |
| **Radial RMSE** | √(Σ(dx² + dy² + dz²) / n) | 3D RMSE |
| **Horizontal MAE** | Σ|√(dx² + dy²)| / n | Mean absolute horizontal error |
| **Vertical MAE** | Σ|dz| / n | Mean absolute vertical error |
| **95th Percentile** | Sort residuals, take value at 0.95 × n | Non-parametric accuracy measure |
| **Standardized Residual** | residual / accuracy_estimate | Should follow N(0,1) if accuracies correct |
| **Chi-Square Test** | Σ(standardized_residual²) ~ χ²(df) | Tests if residuals match stated accuracies |
| **Outlier** | |standardized_residual| > 3.0 | Beyond 3σ |

---

## 4. Surface Quality Checks

### 4.1 LiDAR-Derived Surface Validation

| Check | Method | Threshold | Reference |
|-------|--------|-----------|-----------|
| **Point Density** | Points/m² in 10m grid | ≥ 0.7 × nominal density | ASPRS |
| **Ground Classification Accuracy** | Checkpoints in open terrain | ≥ 95% correct class | ASPRS |
| **Breakline Adherence** | TIN vertices on breaklines | 100% within 1cm | Internal |
| **Surface Smoothness** | Second derivative (curvature) | No spikes > 3σ | Internal |
| **Hole Detection** | NODATA areas in grid | Documented, < 1% of area | Internal |
| **Edge Matching** | Adjacent tile boundaries | < 5cm vertical difference | USGS |

### 4.2 DTM vs DSM Comparison

```rust
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DTMDSMComparison {
    pub dtm: TerrainModel,
    pub dsm: TerrainModel,
    pub vegetation_height: EngineeringGrid,  // DSM - DTM
    pub building_height: EngineeringGrid,    // Extracted buildings
    pub statistics: ComparisonStatistics,
}
```

---

## 5. Feature Extraction Quality

### 5.1 ISPRS-Style Metrics

| Metric | Formula | Description |
|--------|---------|-------------|
| **Completeness** | TP / (TP + FN) | Fraction of reference features detected |
| **Correctness** | TP / (TP + FP) | Fraction of detected features that are real |
| **Quality** | TP / (TP + FP + FN) | Overall quality (F1 equivalent) |
| **Completeness (Tolerant)** | TP_tol / (TP_tol + FN) | Within 1 cell tolerance |
| **Correctness (Tolerant)** | TP_tol / (TP_tol + FP) | Within 1 cell tolerance |

Where:
- TP = True Positive (reference feature matched)
- FP = False Positive (detected but no reference)
- FN = False Negative (reference but not detected)
- TP_tol = TP within tolerance buffer

### 5.2 Per-Object Validation

| Object Type | Validation Checks |
|-------------|-------------------|
| Building | Footprint IoU > 0.8, height error < 0.5m, roof shape match |
| Road | Centerline offset < 0.3m, width error < 0.2m, curvature continuity |
| Parcel | Boundary closure < 0.01m, area error < 1%, topology clean |
| Drainage | Invert continuity, pipe slope > minimum, structure connectivity |

---

## 6. Quality Dashboard (UI)

### 6.1 Dashboard Components

```typescript
// src/ui/qa/ValidationDashboard.tsx

interface ValidationDashboardProps {
  projectId: string
  onValidationComplete: (report: QualityReport) => void
}

export function ValidationDashboard({ projectId, onValidationComplete }: ValidationDashboardProps) {
  const [status, setStatus] = useState<'idle' | 'running' | 'complete' | 'error'>('idle')
  const [results, setResults] = useState<ValidationResults>()
  const [filters, setFilters] = useState<ValidationFilters>({
    severity: ['Error', 'Warning'],
    geometryType: 'all',
    quality: 'all',
    layer: 'all',
  })
  
  const runValidation = async () => {
    setStatus('running')
    try {
      const report = await engineeringValidationEngine.validateProject(projectId)
      setResults(report)
      setStatus('complete')
      onValidationComplete(report)
    } catch (error) {
      setStatus('error')
    }
  }
  
  return (
    <div className="validation-dashboard">
      <DashboardHeader 
        status={status} 
        onRun={runValidation}
        overallPass={results?.overallPass}
      />
      
      <ValidationFilters 
        filters={filters} 
        onChange={setFilters}
        counts={results?.countsByFilter}
      />
      
      <ValidationSummary 
        statistics={results?.statistics}
        acceptanceCriteria={results?.acceptanceCriteria}
      />
      
      <ValidationResultsTable 
        findings={results?.findings}
        filters={filters}
        onFeatureSelect={handleFeatureSelect}
      />
      
      <ValidationMap 
        findings={results?.findings}
        selectedFeature={selectedFeature}
      />
    </div>
  )
}
```

### 6.2 Real-Time Feedback

- **Inline validation** during editing (red/green vertex highlights)
- **Batch validation** on save/export (progress bar, cancelable)
- **Continuous validation** for streaming data (LiDAR tiles, survey points)

---

## 7. Quality Report Generation

### 7.1 Report Template

```markdown
# Engineering Quality Report

**Project:** {project_name}
**Dataset:** {dataset_name}
**Report ID:** {report_id}
**Generated:** {timestamp}
**Generated By:** {operator}
**Software:** Cityscape Master Plan Builder v{version} (engineering-validation v{version})

---

## Executive Summary

{Overall status: PASS/CONDITIONAL PASS/FAIL}

{Summary of findings, key metrics, acceptance decision}

---

## 1. Dataset Identification

| Property | Value |
|----------|-------|
| Dataset Name | {name} |
| Source | {source_dataset} |
| Acquisition Date | {date} |
| Sensor | {sensor} |
| Processing Software | {software} |
| Processing Date | {date} |
| CRS (Horizontal) | {authority}:{code} @ {epoch} |
| CRS (Vertical) | {vertical_datum} ({geoid_model}) |
| Area | {area_km2} km² |
| Feature Count | {count} |

---

## 2. Coordinate Reference System

### 2.1 Horizontal CRS
- Authority: {authority}
- Code: {code}
- Name: {name}
- Datum: {datum_name} ({realization})
- Epoch: {epoch}
- Projection: {method} with parameters...

### 2.2 Vertical CRS
- Datum: {vertical_datum}
- Geoid Model: {geoid_model}
- Unit: metre

### 2.3 Transformations Applied
| Step | Source CRS | Target CRS | Method | Accuracy (RMSE) |
|------|------------|------------|--------|-----------------|
| 1 | WGS84 | UTM 38N | Direct | < 1mm |
| 2 | UTM 38N | Local Site | Calibration | 2mm H / 3mm V |

---

## 3. Geometry Validation Results

### 3.1 Summary

| Rule Set | Total Checks | Passed | Warnings | Errors | Pass Rate |
|----------|--------------|--------|----------|--------|-----------|
| Topology (VR-004 to VR-011) | {n} | {p} | {w} | {e} | {rate}% |
| Metadata (VR-001 to VR-003, VR-017) | {n} | {p} | {w} | {e} | {rate}% |
| Domain-Specific (VR-012 to VR-016) | {n} | {p} | {w} | {e} | {rate}% |

### 3.2 Findings (Errors & Warnings)

| ID | Severity | Rule | Message | Feature Count | Affected Features |
|----|----------|------|---------|---------------|-------------------|
| F-001 | Error | VR-006 | Self-intersection in parcel P-101 | 1 | P-101 |
| F-002 | Warning | VR-010 | Sliver triangle in TIM-001 | 3 | TIM-001 tri 12, 45, 78 |

---

## 4. Survey Accuracy Validation

### 4.1 Control Points

| Point ID | Type | Easting | Northing | Elevation | Horiz RMSE | Vert RMSE |
|----------|------|---------|----------|-----------|------------|-----------|
| BM-001 | H/V | 466800.123 | 2753400.456 | 100.123 | 0.005 | 0.008 |
| ... | ... | ... | ... | ... | ... | ... |

### 4.2 Independent Checkpoints

| Point ID | Source | Control Easting | Check Easting | dx | dy | dz | Horiz | Vert | Pass |
|----------|--------|-----------------|---------------|----|----|----|-------|------|------|
| CP-001 | NGS | 466850.000 | 466850.012 | 0.012 | -0.008 | 0.005 | 0.014 | 0.005 | ✅ |
| ... | ... | ... | ... | ... | ... | ... | ... | ... | ... |

### 4.3 Statistics

| Metric | Value | Threshold | Pass |
|--------|-------|-----------|------|
| Horizontal RMSE | 0.018 m | ≤ 0.050 m | ✅ |
| Vertical RMSE | 0.012 m | ≤ 0.030 m | ✅ |
| Horizontal Max | 0.042 m | ≤ 0.150 m | ✅ |
| Vertical Max | 0.028 m | ≤ 0.100 m | ✅ |
| Horizontal 95th %ile | 0.035 m | — | — |
| Outlier Count | 0 / 25 | ≤ 5% | ✅ |
| Chi-Square Test | Passed (p=0.42) | Pass | ✅ |

---

## 5. Surface Quality (Terrain)

| Check | Result | Threshold | Pass |
|-------|--------|-----------|------|
| Point Density (open) | 8.2 pts/m² | ≥ 6.0 pts/m² | ✅ |
| Ground Classification | 97.3% | ≥ 95% | ✅ |
| Breakline Adherence | 100% | 100% | ✅ |
| Hole Area | 0.02% | < 1% | ✅ |
| Tile Edge Match | 0.008 m | < 0.050 m | ✅ |

---

## 6. Feature Extraction Quality

| Feature Type | Reference Count | Detected | Completeness | Correctness | Quality |
|--------------|-----------------|----------|--------------|-------------|---------|
| Buildings | 142 | 138 | 97.2% | 95.7% | 92.9% |
| Roads | 89 | 87 | 97.8% | 96.6% | 94.4% |
| Parcels | 56 | 56 | 100% | 98.2% | 98.2% |
| Drainage | 34 | 31 | 91.2% | 93.5% | 85.3% |

---

## 7. Acceptance Criteria Evaluation

| Criterion | Metric | Value | Threshold | Mandatory | Pass |
|-----------|--------|-------|-----------|-----------|------|
| H-RMSE | horizontal_rmse | 0.018 m | ≤ 0.050 m | Yes | ✅ |
| V-RMSE | vertical_rmse | 0.012 m | ≤ 0.030 m | Yes | ✅ |
| ... | ... | ... | ... | ... | ... |

**Overall: ALL MANDATORY CRITERIA MET**

---

## 8. Known Limitations

1. Vegetation classification in dense canopy: 92% accuracy (below 95% target)
2. Building roof extraction: flat roofs only; complex roofs not validated
3. Drainage inverts: interpolated from LiDAR; not surveyed
4. Control point BM-005: not recovered; used calculated position

---

## 9. Sign-Off

| Role | Name | License # | Date | Signature |
|------|------|-----------|------|-----------|
| Survey Manager | {name} | {license} | {date} | {hash} |
| QA Engineer | {name} | — | {date} | {hash} |
| Project Manager | {name} | — | {date} | {hash} |

---

## Appendix A: Formulas

### A.1 RMSE
RMSE = √(Σ(residual²) / n)

### A.2 MAE
MAE = Σ|residual| / n

### A.3 Chi-Square Test
χ² = Σ(standardized_residual²) ~ χ²(df = 3n - u)
where u = number of unknown parameters in adjustment

### A.4 Standardized Residual
standardized = residual / accuracy_estimate

### A.5 ISPRS Completeness
Completeness = TP / (TP + FN)

### A.6 ISPRS Correctness
Correctness = TP / (TP + FP)

---

*End of Report Template*
```

### 7.2 Report Output Formats

| Format | Use Case | Generation |
|--------|----------|------------|
| **HTML** | Web viewing, interactive | Default |
| **PDF** | Formal delivery, printing | `wkhtmltopdf` or `print-js` |
| **JSON** | Machine parsing, CI/CD | API response |
| **GeoPackage** | GIS integration | Export with findings as layers |

---

## 8. Continuous QA/QC

### 8.1 Automated Gates

| Gate | Trigger | Action on Fail |
|------|---------|----------------|
| Pre-commit | `git commit` | Block commit (run `cargo test`, `npm test`) |
| PR Validation | Pull Request | Block merge (full test suite + validation) |
| Nightly Build | Schedule | Full validation on test datasets |
| Release Candidate | Tag | Full QA/QC on all golden datasets |
| Data Import | User upload | Real-time validation, block on errors |

### 8.2 Regression Detection

- **Golden dataset hashes** stored in repo
- **Validation metrics** tracked per commit (Grafana/Prometheus)
- **Alert on metric degradation** > 10% from baseline

---

## 9. Roles & Responsibilities

| Role | Responsibilities |
|------|------------------|
| **Survey Manager** | Approves acceptance criteria, signs off reports, licenses |
| **QA Engineer** | Maintains validation rules, golden datasets, automation |
| **Surveying Engineer** | Designs checkpoint networks, analyzes residuals |
| **Geometry Engineer** | Implements validation algorithms, ensures correctness |
| **TypeScript Engineer** | Builds dashboard, real-time feedback, report UI |
| **Project Manager** | Tracks quality metrics, schedules reviews, escalates |

---

## 10. Training & Certification

| Training | Audience | Frequency |
|----------|----------|-----------|
| Validation Rules Workshop | All Engineers | Quarterly |
| Checkpoint Survey Procedures | Survey Team | Per Project |
| Report Interpretation | PMs, Clients | Per Project |
| Tool Certification (GIS, CAD) | Operators | Annual |

---

*End of Engineering QA/QC Strategy Document*