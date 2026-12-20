# دليل المستخدم: رفع بيانات LiDAR ومعالجتها وعرضها

يشرح هذا الدليل كيف ترفع مسحاً ليدارياً (LAS أو LAZ)، وكيف تعالجه للعرض على **الويب** أو لتطبيقات **أندرويد وآيفون**، وكيف تستخرج منه **بيانات GIS** (المباني والشوارع والأشجار والمياه والجسور)، وكيف تستخدم الناتج.
*(English summary at the end.)*

---

## 1. التشغيل

المتطلبات: Node.js 20 أو أحدث، و Rust (فقط لبناء المحوّل أول مرة).

```powershell
npm install
npm run mpt:build      # يبني المحوّل rust/target/release/mpt.exe مرة واحدة
npm run dev            # يفتح التطبيق على http://localhost:5173
```

للتشغيل من نسخة مبنية استخدم `npm run build` ثم `npm run preview`، وخدمة المعالجة تعمل في الحالتين.

> خدمة المعالجة تعمل **على هذا الجهاز فقط**، فلا تقبل الطلبات من أجهزة أخرى في الشبكة. إن احتجت ذلك فشغّل الخادم مع `LIDAR_ALLOW_LAN=1`.
> إذا شغّلت النسخة المبنية بخادم ملفات ثابت (مثل `python -m http.server`) فلن يظهر زر الرفع، لأنه لا يوجد خادم يعالج البيانات.

## 2. رفع البيانات

1. انقر زر **«رفع بيانات LiDAR»** أعلى الشاشة. يظهر في عرض المدينة، وفي وضع المحرّر عند فتح العرض التجريبي.
2. اسحب الملفات إلى المربع أو انقره لاختيارها:
   - **سحابة النقاط:** ملف `.las` أو `.laz` واحد أو أكثر، ويقبل COPC (`.copc.laz`). الملفات المتعددة المتجاورة تُدمج في مشهد واحد.
   - **صورة جوية (اختيارية):** ملف `.tif` أو `.tiff` بنفس نظام إحداثيات النقاط، فتُكسى بها التضاريس والأسطح. بدونها يولّد المحوّل لوناً شبيهاً بالصورة الجوية من شدة الانعكاس والتصنيف.
3. اكتب **اسم المشروع**، ومنه يُشتق اسم المجلد، مثل `port-waikato`.
4. اختر **المعالجة من أجل**. يمكن اختيار أكثر من خيار، فيُنتج المحوّل كل نسخة على حدة. خيار **«بيانات GIS»** موضّح في القسم 5.

| | **الويب** | **أندرويد وآيفون** |
|---|---|---|
| الاستخدام | العرض في المتصفح داخل هذا التطبيق | طبقة MapLibre Native في تطبيقات Kotlin و Swift |
| سحابة النقاط | نعم، 250 ألف نقطة لكل بلاطة | لا، إلا إذا فعّلتها في الإعدادات المتقدمة |
| دقة التضاريس (TIN) | 0.15 م | 0.35 م |
| خامة التضاريس | حتى 1024 بكسل لكل بلاطة | حتى 512 بكسل |
| المباني والواجهات والأشجار | نعم | نعم |
| الناتج | `public/tiles/uploads/<الاسم>/` | `public/tiles/uploads/<الاسم>-mobile/` مع `mobile.json`، وملف `public/downloads/<الاسم>-mobile.zip` |
| الحجم (مثال: ملف LAZ بحجم 27.6 MB) | 1.6 MB بدون نقاط، و 24 MB مع النقاط | 1.4 MB |

5. **الإعدادات المتقدمة** (اختيارية):
   - **رمز EPSG:** إذا لم يحمل الملف نظام إحداثياته. أمثلة: `32638` لـ UTM 38N في الرياض، و `2193` لنيوزيلندا.
   - **الأصل lat,lon:** إذا لم يكن الإسقاط UTM أو TM معروفاً، ليُحدَّد موقع المشهد على الخريطة.
   - **إعادة بناء المباني** و **نماذج الأشجار:** مفعّلة افتراضياً.
     - **جدران مستقيمة:** تُبنى الأسقف على شبكة خلايا، ثم تُسحب زوايا الحافة الخارجية حتى 1.2 م إلى مخطط المبنى المقوَّم، فتخرج الجدران مستقيمة ومتعامدة بدل الدرجات المسننة.
     - **دمج الجزر:** قطع السقف الصغيرة (أقل من 2.5 م²) المحاطة بسطح آخر تُدمج فيه، فتزول البقع والأسنان البارزة فوق السقف.
     - **حواف مستقيمة بين أجزاء السقف:** الحد بين جزأين على ارتفاعين مختلفين يُبسَّط (0.4 م) وتُسحب زواياه حتى 1.0 م، فيخرج الجدار الفاصل خطاً مستقيماً.
   - **سحابة النقاط (الويب):** أطفئها إذا أردت الشبكات فقط بحجم أصغر بكثير.
   - **سحابة النقاط في الجوال أيضاً:** تزيد حجم الحزمة نحو 15 ضعفاً، فاستخدمها عند الحاجة فقط.
6. انقر **«رفع ومعالجة»**:
   - يُرفع كل ملف على أجزاء حجم كل منها 8 MB. إذا انقطع الاتصال يكمل الرفع من آخر جزء وصل.
   - يُعالَج طلب واحد في كل مرة، والباقي ينتظر في قائمة.
   - يظهر شريط التقدم وسجل المحوّل مباشرة بمراحله: قراءة النقاط، ثم التصنيف، ثم التضاريس، ثم المباني، ثم الأشجار، ثم الكتابة.
   - **«إلغاء»** يوقف الرفع أو المعالجة ويحذف الملفات المرفوعة.

حد الحجم 20 GB لكل طلب، ويمكن تغييره بـ `LIDAR_MAX_GB`. تُحذف الملفات الأصلية المرفوعة من `.lidar-jobs/` بعد نجاح المعالجة توفيراً للمساحة.

## 3. عرض النتيجة على الويب

عند انتهاء المعالجة انقر **«عرض في المتصفح»**، فيفتح التطبيق الرابط:

```
http://localhost:5173/?tileset=/tiles/uploads/<الاسم>/tileset.json
```

- التحكم: سحب يسار للتحريك، سحب يمين للتدوير والإمالة، العجلة للتقريب، `W A S D` للتنقّل، `Q / E` للاستدارة، `Home` للعودة إلى البداية.
- لعرض أكثر من مشهد معاً كرّر المعامل: `?tileset=...&tileset=...`.
- للنشر على خادم آخر انسخ مجلد `public/tiles/uploads/<الاسم>/` كما هو. كل ملفاته ثابتة ويمكن تخزينها مؤقتاً.

قائمة **«البيانات المعالجة»** أسفل النافذة تعرض كل ما عولج سابقاً، مع رابط العرض أو التنزيل.

## 4. الاستخدام في أندرويد وآيفون

بعد معالجة «أندرويد وآيفون»:
1. انقر **«تنزيل حزمة الجوال»** لتنزيل `<الاسم>-mobile.zip`. تحوي الحزمة `tileset.json` وبلاطات `.mpt` وملف `mobile.json`.
2. يعرض `mobile.json` موقع المشهد (`origin`) والحجم وعدد البلاطات، وإعدادات الطبقة المقترحة:
   `maxScreenError: 24`، و `budgetMB: 150`، و `pointSize: 2`، و `heightMetres: 0`.
3. لديك طريقتان لتوصيل البيانات:
   - **دون اتصال:** فك الحزمة داخل التطبيق، في `filesDir` على أندرويد أو في الـ bundle على iOS، ثم حمّلها بمسار `file://`.
   - **عبر الإنترنت:** ارفع المجلد إلى خادم https واستخدم رابط `tileset.json`.

**أندرويد (Kotlin، الوحدة `mobile/android/mpt-maplibre`):**
```kotlin
val opts = MptLayer.Options(maxScreenError = 24.0, budgetMB = 150.0, pointSize = 2.0)
map.getStyle { style ->
    MptLayer.load("file://" + File(filesDir, "site-mobile/tileset.json").path, opts) { layer -> layer.addTo(style) }
}
```

**آيفون (Swift، الحزمة `mobile/ios` ← `MPTMapLibre`):**
```swift
var opts = MPTLayer.Options(); opts.maxScreenError = 24; opts.budgetMB = 150
let url = Bundle.main.url(forResource: "tileset", withExtension: "json", subdirectory: "site-mobile")!
MPTLayer.load(url: url, options: opts) { result in
    if case .success(let layer) = result { mapView.style?.addLayer(layer) }
}
```

تعرض نافذة الرفع هذه الشيفرة جاهزة باسم مشروعك. يجب أن يكون المشهد مرتبطاً بموقع جغرافي (`"georeferenced": true` في `mobile.json`)، وإلا فحدّد EPSG أو الأصل وأعد المعالجة. تفاصيل البناء (cargo-ndk و XCFramework) في `mobile/README.md`.

## 5. استخراج بيانات GIS

يستخرج خيار **«بيانات GIS»** طبقات متجهية من سحابة النقاط نفسها، جاهزة لـ QGIS و ArcGIS و MapLibre و Leaflet. الملفات بصيغة **GeoJSON** وبإحداثيات **WGS84 (EPSG:4326)**، ولا تحتاج تحويلاً.

عند الانتهاء تعرض النافذة:
- زر **«تنزيل طبقات GIS»**، وينزّل الملف `<الاسم>-gis.zip`.
- صورة معاينة للطبقات فوق صورة جوية مولّدة.
- جدولاً بعدد العناصر ومساحاتها، وروابط لكل ملف على حدة.

تُحفظ النتائج في `public/gis/<الاسم>/`.

> **غطِّ المنطقة كاملة:** تُوزَّع مسوحات الليدار عادة على عدة ملفات (بلاطات)، ولا تُستخرج الطبقات إلا من الملفات المرفوعة. ارفع كل ملفات المنطقة معاً في عملية واحدة. مثال ذلك أن ملفات Port Waikato الستة تغطي معاً 1920 × 1440 م، بينما يغطي كل ملف منها جزءاً فقط.

| الملف | الهندسة | ما يحويه | أهم الخصائص |
|---|---|---|---|
| `buildings.geojson` | Polygon | حدود المباني (البصمة) مأخوذة من الأسقف المعاد بناؤها | `height_m`، `ground_elev_m`، `roof_top_elev_m`، `footprint_m2`، `roof_type` (flat, gable, hip, shed, mixed, complex)، `roof_planes`، `orientation_deg`، `floors_est`، `points` |
| `roads.geojson` | Polygon | أسطح الشوارع (`kind: road`) والمساحات المرصوفة كالمواقف والساحات (`kind: paved_area`) | `kind`، `area_m2` |
| `road_centerlines.geojson` | LineString | محاور الشوارع | `length_m`، `width_m` (العرض المقدّر) |
| `trees.geojson` | Point | موقع كل شجرة | `height_m`، `crown_diameter_m`، `crown_base_m`، `type` (conifer/broadleaf)، `ground_elev_m` |
| `water.geojson` | Polygon | المسطحات المائية (التصنيف 9) | `area_m2`، `surface_elev_m` |
| `bridges.geojson` | Polygon | أسطح الجسور (التصنيف 17) | `deck_elev_m`، `clearance_m`، `length_m`، `width_m` |
| `summary.json` | — | ملخص: عدد العناصر والمساحات، ونظام الإحداثيات، والمساحة المغطاة. يحوي أيضاً `frame` (الإطار المحلي: الأصل بخط العرض والطول، والأصل بالشبكة المسقطة، وزاوية الدوران) و `dem` (وصف نموذج الأرض) | — |
| `dem.f32` | — | نموذج ارتفاعات الأرض بخلايا حجمها `dem.cell_m` في الملخص، عادة 1 م (float32، أول صف هو الشمال). فوق المياه يحمل منسوب سطح الماء بدل القاع، حتى يتبع النهر انحداره. يُستخدم لإسقاط الطبقات على الأرض في العارض | — |
| `preview.png` | — | صورة المعاينة | — |

كل الارتفاعات بالمتر. تنتهي أسماء المناسيب بـ `_elev_m` وتُقاس من مرجع ارتفاعات الملف الأصلي، أما `height_m` فارتفاع فوق الأرض.

**كيف تُستخرج الطبقات:**
- **المباني:** تُرسم بصمة كل مبنى من مثلثات سقفه المعاد بناؤه، ثم **تُقوَّم**:
  - يُحسب اتجاه الجدران الرئيسي من أطوال الأضلاع، وتُرسم المثلثات على شبكة (0.25 م) مُدارة على هذا الاتجاه، فيكون كل ضلع من المخطط موازياً لأحد محوري المبنى.
  - تُزال الدرجات الأقصر من 1 أو 1.5 أو 2 م: يُدمج الجداران المتوازيان على جانبيها (بوزن طوليهما)، وإلا يُمدّ الجداران المتجاوران حتى يلتقيا.
  - الجدار المائل فعلاً يُرسم كضلع مستقيم واحد، بشرط أن يكون طوله 3 م على الأقل وأن يميل 15° على الأقل عن المحورين. أما الدرجات الأقصر فتبقى قائمة، ولا تتحول إلى زوايا مشطوفة.
  - من بين البدائل (اتجاهان، وثلاث خطوات، ومع معالجة الجدران المائلة وبدونها) يُختار الأقل زوايا بين البدائل التي لا يقل تطابقها (IoU) مع شكل السقف عن الأفضل بأكثر من 0.03.
  - يُرفض المخطط الدَّرَجي (ذو الزوايا الكثيرة على جناح مائل) إذا زاد على البديل المبسّط بأكثر من 4 زوايا دون أن يتفوق عليه في التطابق.
  - يُعتمد المخطط القائم إذا بلغ تطابقه 0.85 على الأقل. وإلا يبقى الشكل المتتبَّع مبسّطاً، كما في المباني الدائرية والمنشآت غير المنتظمة.
- **الشوارع:** عند طول موجة الليزر 1064 نانومتر يعكس الأسفلت قليلاً والعشب كثيراً. لذلك تُعدّ الخلية (0.5 م) شارعاً إذا كانت نقاطها الأرضية داكنة وملساء وليس فوقها نبات، أو إذا كانت مصنّفة 11 (سطح طريق). يُحسب حد الشدة تلقائياً بطريقة Otsu.
  - ما كان طويلاً وضيقاً (عرض 2.5–20 م، وطوله 4 أضعاف عرضه على الأقل) يُعدّ شارعاً.
  - ما كان أعرض وأقل من 2 هكتار ومتصلاً بالشوارع يُعدّ مساحة مرصوفة.
  - المساحات الداكنة الملاصقة للماء تُستبعد، لأن الرمل المبلل والطين داكنان مثل الأسفلت.
  - تُستبعد الخلايا التي تقع تحت ظلة الأشجار (التصنيفان 4 و 5)، وكذلك المقاطع التي يقع معظمها داخل الغابة. أرض الغابة المظللة داكنة أيضاً.
  - تُنعَّم حواف أسطح الشوارع.
- **محاور الشوارع:**
  - تُبنى كشبكة متصلة من هيكل أسطح الشوارع: تُقطع عند التقاطعات فقط، وتُحذف الزوائد القصيرة (أقل من 16 م) والقطع المعزولة (أقل من 15 م).
  - تُنعَّم الخطوط.
  - يُوصل طرف الشارع المنقطع بأقرب شارع أمامه، حتى 15 م وضمن 30° من اتجاهه، ليعبر الانقطاعات تحت الأشجار.
- **المياه والجسور:** تُؤخذ من تصنيف المزوّد (9 و 17) إن وُجد في الملف. تُنعَّم حواف المياه، ويُحسب منسوب سطح الماء محلياً لكل موضع، فيُرسم النهر على انحداره لا كسطح مستوٍ.

**ملاحظات الدقة:**
- إن لم يُعرف نظام الإحداثيات تُكتب الإحداثيات بشبكة الملف الأصلية ويظهر تنبيه. أدخل رمز EPSG أو الأصل وأعد المعالجة.
- الشوارع تقدير آلي:
  - الطرق الترابية والحصوية والإسمنت الفاتح لا تُكتشف، لأنها تعكس الليزر مثل العشب.
  - الشوارع تحت الأشجار الكثيفة قد تنقطع إذا زاد الانقطاع عن 15 م.
  - راجع النتيجة قبل استخدامها في أعمال المساحة.
- إذا كان الملف لا يحوي التصنيفين 9 و 17 فستكون طبقتا المياه والجسور فارغتين.

### عرض الطبقات على الخريطة داخل التطبيق

اضغط **«عرض على الخريطة»** في نافذة النتيجة، أو الرابط نفسه بجوار المجموعة في قائمة السجل. تُرسم الطبقات فوق المشهد ثلاثي الأبعاد:
- المباني: حدود البصمة عند الأرض وغطاء شفاف بارتفاع السقف.
- أسطح الشوارع والمساحات المرصوفة: ملوّنة ومُسقطة على سطح الأرض.
- محاور الشوارع: خطوط حمراء.
- الأشجار: أقراص خضراء بقطر التاج عند قمة الشجرة.
- المياه والجسور: عند منسوب السطح وسطح الجسر.

في اللوحة أعلى الشاشة:
- مربع اختيار لكل طبقة لإظهارها أو إخفائها، مع لونها وعدد عناصرها.
- **انقر على أي عنصر** فتظهر بطاقة بخصائصه (الارتفاع، المساحة، نوع السقف…) ويُحدَّد بإطار أبيض. أغلق البطاقة بزر ×.

إن رُفعت البيانات نفسها بخيار «الويب» أيضاً، تُعرض الطبقات فوق نموذجها ثلاثي الأبعاد. وإلا فتُعرض فوق المشهد الافتراضي، وتُوضع في مكانها الصحيح فقط إن كان المشهد يغطي المنطقة نفسها.

الرابط يدوياً:
- مع نموذج: `/?tileset=/tiles/uploads/<الاسم>/tileset.json&gis=/gis/<الاسم>/`
- فوق المشهد الافتراضي: `/?gis=/gis/<الاسم>/`

يمكن تكرار `gis=` لعرض أكثر من مجموعة.

## 6. سطر الأوامر (بدون واجهة)

كل ما تفعله الواجهة متاح بالأمر نفسه:

```powershell
npm run mpt -- lidar scan-a.laz scan-b.laz -o public\tiles\uploads\site --profile web --name site
npm run mpt -- lidar scan-a.laz scan-b.laz -o out\site-mobile --profile mobile --name site-mobile --imagery data\ortho.tif
npm run mpt -- extract scan-a.laz scan-b.laz -o out\site-gis --name site
```

يقبل `extract` أيضاً `--epsg` و `--origin lat,lon`.

خيارات مفيدة:
- `--epsg` و `--origin lat,lon`
- `--no-buildings` و `--no-trees`
- `--no-points` / `--points`
- `--max-points` و `--terrain-error` و `--texture-px` لتعديل أي قيمة افتراضية في الملف التعريفي.

**أرشفة نسخ قديمة** من نفس المنطقة بحجم صغير جداً، بحفظ الفرق فقط عن نسخة أساس:
```powershell
npm run mpt -- pack old-site --base public\tiles\site -o archive\old-site.mptpack
npm run mpt -- unpack archive\old-site.mptpack --base public\tiles\site --out old-site
```

**الواجهة البرمجية للخدمة** (للأتمتة من نفس الجهاز):

| الطلب | الوظيفة |
|---|---|
| `GET /api/lidar/status` | حالة الخدمة ووجود المحوّل |
| `POST /api/lidar/jobs` بجسم `{name, targets:["web","mobile","gis"], epsg?, origin?, buildings?, trees?, points?, mobilePoints?}` | إنشاء طلب |
| `PUT /api/lidar/jobs/<id>/files/<file>?offset=<n>` | رفع جزء من ملف. عند عدم تطابق الإزاحة يرد بـ 409 مع `have` |
| `POST /api/lidar/jobs/<id>/start` | بدء المعالجة |
| `GET /api/lidar/jobs/<id>/events` | متابعة التقدم مباشرة (Server-Sent Events) |
| `DELETE /api/lidar/jobs/<id>` | إلغاء الطلب |
| `GET /api/lidar/datasets` | قائمة النتائج |

## 6.1 مباني LoD2 على الخريطة والتحقق من الدقة

**تجهيز البلاطات:** حوّل `buildings.geojson` إلى بلاطات MLT:
```powershell
npm run mpt -- tiles public\gis\site\buildings.geojson -o public\gis\site\mlt
```
افتح بعدها `/?lod2=/gis/site/mlt/metadata.json`. تظهر المباني بأسقفها وجدرانها فوق خريطة OSM.

**الألوان:**
- الأزرار Roof shape و Height و Fit error تغيّر الألوان مباشرة.
- لون السقف ولون الجدار يُضبطان كلٌّ على حدة بتعابير MapLibre العادية، مثل `match` و `interpolate` و `zoom`.
- أمثلة الكود في `docs/MPT3D_FORMAT.md`.

**المقارنة مع LINZ:**
1. نزّل حدود مباني LINZ للمنطقة نفسها بصيغة GeoJSON.
2. شغّل:
   ```powershell
   npm run mpt -- validate public\gis\site\buildings.geojson --reference linz.geojson -o public\gis\site\validation
   ```
3. زر **LINZ check** في الخريطة يلوّن كل مبنى بحالته: مطابق، أو مطابقة ضعيفة، أو مفقود، أو زائد.

**التحقق اليدوي:**
1. اضغط **Annotate** ثم اختر مبنى.
2. صحّح شكل السقف واتجاه الحافة والارتفاعات، أو علّم «footprint wrong» أو «not a building».
3. اضغط **Save label**. يُحفظ التصنيف في `public/gis/<site>/labels.geojson` عبر `POST /api/gis/labels`.
4. احسب الدقة مقابل التصنيفات:
   ```powershell
   npm run mpt -- validate public\gis\site\buildings.geojson --labels public\gis\site\labels.geojson -o out\labels
   ```

**اختبار اصطناعي:** `npm run mpt -- bench -o bench` يولّد بلدة اصطناعية حقيقتها معروفة بدقة، ثم يقيس الدقة عند كثافات ومستويات ضجيج مختلفة.

## 7. حل المشكلات

| المشكلة | الحل |
|---|---|
| زر الرفع لا يظهر | شغّل التطبيق بـ `npm run dev` أو `npm run preview` على هذا الجهاز، فالخادم الثابت لا يكفي |
| «المحوّل غير مبني» | `npm run mpt:build` |
| المشهد في غير موقعه، أو «not georeferenced» | حدّد رمز EPSG أو الأصل lat,lon في الإعدادات المتقدمة |
| الصورة الجوية لا تظهر | يجب أن تكون بنفس نظام إحداثيات النقاط وأن تغطي المنطقة |
| فشل بسبب المساحة | الناتج يُكتب في `public/tiles/uploads/` و `public/gis/`. احذف النتائج القديمة منهما ومن `public/downloads/` |
| المشهد لا يتحرك أو يظهر فارغاً | تبويب المتصفح في الخلفية يوقف الرسم، فأظهر التبويب أو أعد تحميل الصفحة |
| حزمة الجوال كبيرة | أطفئ «سحابة النقاط في الجوال» |
| طبقة المياه أو الجسور فارغة | الملف لا يحوي التصنيف 9 أو 17 |
| شوارع ناقصة أو زائدة | الشدة تختلف بين أجهزة المسح. راجع `asphalt_threshold` في `summary.json`. يمكن فرض الحد بمتغير البيئة `MPT_ROAD_T` (مثل `0.3`)، و `MPT_DEBUG=1` يطبع توزيع الشدة |

## 8. الحقوق

- بيانات LiDAR والصور الجوية في نيوزيلندا: Toitū Te Whenua LINZ بترخيص CC BY 4.0. أبقِ النسبة ظاهرة عند العرض.
- خامات الواجهات: Poly Haven و ambientCG بترخيص CC0. التفاصيل في `public/textures/CREDITS.md`.
- عند رفع بياناتك تأكد أن ترخيصها يسمح بالعرض والتوزيع.

---

## 9. العارض الموحّد (ثلاثي الأبعاد والخريطة)

افتح التطبيق دون معاملات فيظهر الموقع الافتراضي (Port Waikato)، أو حدّد موقعاً بـ `?site=<الاسم>`. اللغة تتبع زر اللغة في التطبيق، وكل اللوحات تدعم العربية والإنجليزية والاتجاه من اليمين لليسار.

### العرضان والكاميرا المشتركة
- زر **ثلاثي الأبعاد / خريطة** في الشريط العلوي يبدّل بين مشهد R3F وخريطة MapLibre.
- الكاميرا مشتركة: عند التبديل يفتح العرض الجديد في المكان والاتجاه نفسيهما. العرض الحالي يُحفظ في الرابط (`?view=map`).

### لوحة الطبقات
- **المشهد ثلاثي الأبعاد:** النموذج (ليدار)، وطبقات GIS (مبانٍ، شوارع، أشجار، مياه، جسور) مع مفتاح لكل طبقة.
- **الخريطة:** مباني LoD2 بثلاثة ألوان (شكل السقف، الارتفاع، خطأ المطابقة) مع مفتاح الألوان، ومقارنة LINZ (مطابق، مطابقة ضعيفة، مفقود، زائد)، وخريطة الأساس OSM.
- **وضع النموذج:** ليدار (الشبكة المستخرجة)، أو **هجين**، أو LoD2 لكل المباني. في الوضع الهجين يحدد المنزلق «LoD2 تحت» كثافة النقاط (نقطة/م²، من 4 إلى 40، الافتراضي 12): المبنى الذي كثافته أقل، وشكل سقفه قابل للبناء وخطأ مطابقته ≤ 0.5 م، يُرسم بـ LoD2. يظهر عدد المباني المستبدلة تحت المنزلق.
- **ذاكرة كرت الشاشة:** مقياس يعرض الاستخدام مقابل الحصة لكل مستهلك (البلاطات، الخريطة...). الحصة الكلية نحو عُشر ذاكرة الجهاز (384 إلى 1024 MB)، وتُغيَّر بـ `?gpuMB=`.

### الأدوات ونية النقر
- **استعراض:** النقر على مبنى أو عنصر GIS يعرض بياناته في لوحة التفاصيل.
- **تصنيف:** النقر على مبنى يفتحه في لوحة وسوم التحقق.
- **قياس:** مسافة، أو مساحة، أو ارتفاع (الارتفاع في العرض ثلاثي الأبعاد فقط)، مع تراجع ومسح.
- كل أداة تحدد ما يستقبل النقرة (`src/workspace/intent.ts`): الاستعراض للمباني ثم GIS ثم التحقق، والتصنيف للمباني فقط، والقياس للسطح فقط، فتمر النقرة عبر ما لا يخص الأداة.

### البحث والإخفاء والعزل
- اكتب رقم المبنى في حقل **مبنى رقم** واضغط Enter لتنتقل الكاميرا إليه.
- في لوحة التفاصيل: **إخفاء** يخفي المبنى في العرضين، و**عزل** يعرض هذا المبنى وحده، و**إظهار الكل** يلغي العزل. شريحة «n مخفي · إظهار» تعيد المخفي.

### الوقت والطقس
فعّل **محاكاة** ثم اختر الساعة (مع تشغيل اليوم)، والتاريخ، وفرق التوقيت، والطقس (صافٍ، غائم، ضباب، مطر، ثلج). يظهر سمت الشمس وارتفاعها، وزر **الآن** يضبط الوقت الحالي.

### التصنيف و«المقترح التالي»
1. اختر **تصنيف** وانقر مبنى (أو «صنّف هذا المبنى» من لوحة التفاصيل).
2. صحّح شكل السقف واتجاه الذروة وارتفاع الحافة وارتفاع السقف، أو علّم «المخطط خاطئ» أو «ليس مبنى»، وأضف ملاحظة.
3. **حفظ الوسم** يكتب إلى `public/gis/<site>/labels.geojson` عبر `POST /api/gis/labels`، و**إزالة** يحذف الوسم.
4. قسم **المقترح التالي** نموذج تعلّم نشط: يتعلم من الوسوم أيّ المباني يخطئ فيها النموذج (خطأ ملاءمة السقف، نقاط قليلة، سقف معقد، مقارنة LINZ...) ويرتّب ستة مبانٍ مقترحة مع احتمال الخطأ وسببه. زر **التالي** ينتقل إليها، وخيار «انتقل للتالي بعد الحفظ» يفعل ذلك تلقائياً.
5. احسب الدقة: `npm run mpt -- validate public\gis\<site>\buildings.geojson --labels public\gis\<site>\labels.geojson -o out\labels`.

### معاملات الرابط
| المعامل | المعنى |
|---|---|
| `?site=<slug>` | يحمّل `/tiles/<slug>/tileset.json` و `/gis/<slug>/` و `/gis/<slug>/mlt/metadata.json` |
| `?view=map` | يفتح عرض الخريطة (وكذلك `?lod2=`) |
| `?gpuMB=<n>` | الحصة الكلية لذاكرة كرت الشاشة بالميغابايت |
| `?tileset=` / `?gis=` / `?lod2=` | مصادر صريحة بدل اصطلاح الموقع |

### متغيرات التطوير (في `npm run dev` فقط)
`__frames` (ساعة إطارات حتمية: `freeze()` و `step(n)` و `settle()` و `capture()`، ومعها `__diffImages`)، و `__vis` (حالة الإخفاء والعزل ووضع النموذج)، و `__gpu` (ميزانية الذاكرة و `state`)، و `__ws` و `__camBridge` (العرض والأداة والكاميرا المشتركة)، و `__store`، و `__mpt` (إحصاءات البلاطات)، و `__rig`، و `__gl` و `__scene` و `__r3f`.

## English summary

1. Run the app with `npm run mpt:build` once, then `npm run dev` (or `npm run preview`).
2. Click **Upload LiDAR data** and drop `.las` / `.laz` files, plus an optional GeoTIFF orthophoto in the same CRS.
3. Choose one or more targets:
   - **Web:** point cloud, 0.15 m terrain, 1024 px textures.
   - **Android & iPhone:** no points, 0.35 m terrain, 512 px textures, `mobile.json`, and a zip.
4. Uploads are chunked and resumable, jobs are queued, and the progress log streams live.
5. When it finishes:
   - **Open in the browser** opens `/?tileset=/tiles/uploads/<slug>/tileset.json`.
   - **Download for mobile** gives a zip to load with `MptLayer.load(...)` (Kotlin) or `MPTLayer.load(url:)` (Swift). Ready-made snippets appear in the panel.
6. **GIS data** writes GeoJSON layers in WGS84 to `public/gis/<slug>/` with a zip, a preview image and a summary table. Layers come only from the uploaded files, so upload every tile of the area at once:
   - `buildings` (footprints with height, roof type and floors; outlines are traced on a grid turned to the walls' main axis, short steps removed, so walls meet at right angles; slanted walls of 3 m or more stay straight edges; an outline is kept only if it matches the roof (IoU ≥ 0.85); the 3D roofs snap their outer corners (≤ 1.2 m) to the same outline and straighten steps between roof parts, and roof islands under 2.5 m² are merged, so walls come out straight);
   - `roads` (road surface and paved areas, from dark, smooth ground returns or class 11; ground under tree canopy and next to water is excluded);
   - `road_centerlines` (a connected network split at junctions, with width; gaps up to 15 m straight ahead are bridged; gravel and dirt tracks are not detected);
   - `trees` (points with height and crown);
   - `water` (class 9; `dem.f32` holds the water surface, so rivers follow their slope) and `bridges` (class 17).
   - **View on the map** opens `/?tileset=…&gis=/gis/<slug>/`. The layers are drawn over the 3D scene and draped on `dem.f32`, with a toggle for each layer; click a feature to see its attributes.
7. CLI equivalents: `npm run mpt -- lidar <files> -o <dir> --profile web|mobile` and `npm run mpt -- extract <files> -o <dir>`.
8. The service listens to this machine only. Set `LIDAR_ALLOW_LAN=1` to open it to the LAN, and `LIDAR_MAX_GB` to change the 20 GB job limit.
9. **LoD2 and validation:**
   - `npm run mpt -- tiles buildings.geojson -o <site>/mlt` builds MLT tiles. Open them with `/?lod2=/gis/<site>/mlt/metadata.json`; roofs and walls are styled separately with MapLibre expressions.
   - `mpt validate buildings.geojson --reference linz.geojson -o <site>/validation` compares against reference outlines. The map's **LINZ check** button shows the result.
   - **Annotate** saves manual labels to `labels.geojson` (`POST /api/gis/labels`), and `mpt validate --labels` scores them.
   - `mpt bench` runs the synthetic benchmark.
   - The format and style API are in `docs/MPT3D_FORMAT.md`.

## Unified viewer (3D + map)

Open the app with no parameters for the default site (Port Waikato), or `?site=<slug>`. All panels follow the app's language toggle (English / Arabic, RTL).

- **Two views, one camera:** the top bar switches **3D** (R3F) and **Map** (MapLibre). The leaving view's camera becomes the shared one, so the other view opens at the same place. The view is kept in the URL (`?view=map`).
- **Layers panel:** in 3D, the LiDAR model and GIS layers (per-layer toggles); on the map, LoD2 buildings themed by roof shape / height / fit error with a legend, LINZ check (matched, poor IoU, missed, false positive) and the OSM basemap.
- **Model modes:** LiDAR mesh, **Hybrid**, or LoD2 for everything. In Hybrid the "LoD2 below" slider (4–40 pts/m², default 12) swaps a building to LoD2 when its point density is lower, its roof shape is buildable and its roof fit error is ≤ 0.5 m; the swapped count is shown.
- **GPU memory meter:** used vs. share per consumer. Total is about 1/10 of device RAM (384–1024 MB), override with `?gpuMB=`.
- **Tools and click intent:** **Inspect** (attributes of a building or GIS feature), **Annotate** (opens the label panel), **Measure** (distance, area, height; height needs 3D; undo / clear). Each tool decides which targets may take a click (`src/workspace/intent.ts`: inspect → building, gis, validation; annotate → building; measure → surface); other targets let the click fall through.
- **Search:** type a building number in "Building #" and press Enter to fly to it.
- **Hide / isolate:** from the inspector, **Hide**, **Isolate** or **Show all**, applied in both views; the "n hidden · show" chip restores hidden buildings.
- **Time & weather:** enable **Simulate**, then set time (with Play day), date, UTC offset and weather (clear, cloudy, fog, rain, snow). Sun azimuth/elevation are shown; **Now** sets the current time.
- **Annotation and "Suggested next":** pick a building in Annotate mode, correct roof shape, ridge direction, eave and roof heights, or flag "footprint wrong" / "not a building", add a note, then **Save label** (`POST /api/gis/labels` → `public/gis/<site>/labels.geojson`) or **Remove**. The **Suggested next** queue is an active-learning model refit on your labels: it ranks six unlabelled buildings by the probability the model is wrong (with reasons: roof fit, few points, complex roof, LINZ footprint, ...). **Next** jumps there; "jump to the next after saving" does so automatically.
- **Scoring:** `npm run mpt -- validate public\gis\<site>\buildings.geojson --labels public\gis\<site>\labels.geojson -o out\labels`.
- **URL parameters:** `?site=<slug>` (tiles, GIS and LoD2 by convention), `?view=map`, `?gpuMB=<n>`, and explicit `?tileset=`, `?gis=`, `?lod2=`.
- **Dev globals (`npm run dev` only), for testing:** `__frames` (deterministic frame clock: `freeze()`, `step(n)`, `settle()`, `capture()`; plus `__diffImages`), `__vis` (hidden / isolated / model state), `__gpu` (budget and `state`), `__ws` and `__camBridge` (view, tool, shared camera), `__store`, `__mpt` (tile stats), `__rig`, `__gl` / `__scene` / `__r3f`.
