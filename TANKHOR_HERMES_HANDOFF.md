# Tankhor — Admin Foundation: انتقال کامل زمینه به Hermes داخل Repository

## وضعیت جاری پس از پذیرش Foundation

`T001–T491` کامل‌اند. طبق [جدول نهایی T491](specs/001-admin-foundation/evidence/phase9-final-groups.md#t491--final-foundation-acceptance)، هر ۲۵ بررسی الزامی Foundation گذشت و پس از علامت‌زدن T491 نیز traceability دوباره تأیید شد. خطای `401` ثبت Passkey در T474 رفع و ورود تازه با امضای مرورگر آزموده شد. برای کار بعدی از [فهرست مهارت‌ها و نقشهٔ تسک‌ها](specs/001-admin-foundation/knowledge/README.md) شروع کنید.

انتشار کل محصول **BLOCKED**، بازگشایی restore تولید **CLOSED** و Test X منتظر WORM مستقل است. [فرم پذیرش خارجی](specs/001-admin-foundation/checklists/acceptance.md) همچنان به شواهد واقعی دستگاه، فناوری کمکی و تأیید مالک طراحی نیاز دارد.

## آرشیو تاریخی — تمام بخش‌های زیر مربوط به ۲۰۲۶-۱۱-۲۳ هستند

«وضعیت فعلی»، دستور ادامهٔ T474 و «گام بعد» در ادامه نقلِ همان زمان‌اند؛ مجوز یا برنامهٔ اجرایی امروز نیستند.

> **نوع سند:** Project-local Handoff / Engineering Context / Execution Guide برای **Hermes Agent** هنگام اجرا در دایرکتوری پروژهٔ Tankhor.  
> **نام فایل پیشنهادی در ریشهٔ مخزن:** `./TANKHOR_HERMES_HANDOFF.md`  
> **تاریخ تهیهٔ زمینه:** ۲۰۲۶-۱۱-۲۳؛ همهٔ وضعیت‌ها Snapshot تاریخی‌اند و باید با Working Tree فعلی سنجیده شوند.  
> **زبان توضیحات:** فارسی؛ شناسه‌ها، دستورات، قراردادها و مسیرها به انگلیسی دقیق حفظ شده‌اند.  
> **آخرین وضعیت گزارش‌شده:** `T468–T473` تکمیل؛ **`T474` اولین تسک ناتمام**؛ `T475` شروع نشده؛ **۴۹۱ شناسهٔ تسک**.  
> **مرز امنیتی:** Production Restore Gate **CLOSED** است؛ نه Disaster Recovery امن، نه Browser E2E کامل هر دو Backend، نه Workspace CI سبز اثبات شده است.  
> **مهم:** Hermes باید تمام فایل‌های مرجع را **مستقیماً از روی فایل‌سیستم پروژه** بخواند. **هیچ نیازی به Upload کردن `tasks.md`، `AGENTS.md`، `spec.md` یا بقیهٔ فایل‌های داخل مخزن نیست.**

---

## ورود سریع: راه‌اندازی Hermes در Root پروژه (این بخش را اول بخوان)

این نسخه برای **اجرای Hermes داخل خود Repository** بازنویسی شده است، نه برای چت با مدلی که به فایل‌های پروژه دسترسی ندارد. آن را در ریشهٔ واقعی مخزن قرار بده؛ مسیرهای زیر همگی نسبت به همان ریشه‌اند:

```text
<PROJECT_ROOT>/
├── TANKHOR_HERMES_HANDOFF.md           # همین فایل
├── AGENTS.md
├── Cargo.toml
├── .specify/memory/constitution.md
├── docs/README.md
├── specs/001-admin-foundation/tasks.md
├── specs/001-admin-foundation/evidence/t474-webauthn.md
└── e2e/...
```

**متن کوتاهی که می‌توان در آغاز Session جدید Hermes به آن داد:**

```text
You are running inside the Tankhor Git working tree.
Read ./TANKHOR_HERMES_HANDOFF.md completely from the local filesystem
(in multiple chunks if needed), including section 17.
Do not ask me to upload any repository files.
First verify the actual project root and read the authoritative files
listed in the handoff from disk; inspect git status and current evidence.
Treat historical checkpoints as reported, not current proof.
Preserve the production restore CLOSED gate and the existing changes.
Then continue within the most recent narrowly authorized T474 scope,
starting with the real WebAuthn ceremony PostgreSQL round-trip diagnostic.
Use genuine RED/GREEN evidence and stop on an authoritative conflict.
Before making edits, show me the verified checkpoint and exact intended files.
```

### Preflight الزامی Hermes (از محیط واقعی، نه بر اساس حدس)

1. با ابزارهای فایل/ترمینال Hermes، `pwd` و `git rev-parse --show-toplevel` را بررسی کن. اگر `terminal.cwd` به جای دیگری اشاره دارد، یا Backend روی Docker/SSH است، **محل واقعیِ قابل‌مشاهدهٔ مخزن را پیدا و تأیید کن**؛ فرض نکن مسیر Host در Container همان مسیر است.
2. `./TANKHOR_HERMES_HANDOFF.md` را با ابزار `read_file` بخوان؛ اگر خروجی محدود شد، **تکه‌تکه و تا پایان فایل** ادامه بده. اگر این ابزار موجود نبود از ابزار فایل/ترمینال واقعی موجود استفاده کن. `read_file`, `search_files`, `patch` فقط نام ابزارهای متداول Hermes هستند، نه مجوز دورزدن محدودیت‌های محیط.
3. فایل‌های مرجع را **مستقیم با مسیر پروژه** باز کن: `./AGENTS.md`، `./docs/README.md`، `./.specify/memory/constitution.md`، `./specs/001-admin-foundation/tasks.md`، `./specs/001-admin-foundation/{spec,plan,data-model,research,quickstart}.md`، همهٔ `./specs/001-admin-foundation/contracts/*.md` و `./specs/001-admin-foundation/evidence/t474-webauthn.md`.
4. **حتماً ابتدا `AGENTS.md` و ترتیب مرجعیت اعلام‌شده در `docs/README.md` را بخوان.** اگر فایل ناموجود است، آن را حدس نزن؛ با `search_files`/`rg --files` جست‌وجو و فقدان را گزارش کن. از نام یک فایل نتیجه نگیر که Implementation آن انجام شده است.
5. وضعیت آخرین تغییرات را با `git status --short`, `git diff --check`, `git diff --stat` و محتوای واقعی Evidence تطبیق بده. هیچ دستور مخرب Git اجرا نکن؛ فایل Handoff نیز خودش جزء Git Worktree ممکن است باشد و نباید پاک شود.
6. پس از Preflight، **وضعیت موجود را در یک Checkpoint فارسی با شواهد واقعی** اعلام کن؛ سپس تنها در محدودهٔ مجوز قبلی به سراغ تست متمرکز Seal → PostgreSQL Commit/Read → Reopen برای `401` برو. اصلاح Production فقط پس از اثبات Root Cause و RED معتبر مجاز است؛ اگر Governing Document مغایر بود STOP.

دستورهای ابتدایی صرفاً **خواندنی** و برای محیط Terminal هستند:

```bash
pwd
git rev-parse --show-toplevel
git status --short
git diff --check
test -f ./AGENTS.md
test -f ./specs/001-admin-foundation/tasks.md
test -f ./specs/001-admin-foundation/evidence/t474-webauthn.md
```

**نکتهٔ مسیر:** `sandbox:/mnt/data/...` فقط لینک دانلود از ChatGPT است؛ **نباید به Hermes به‌عنوان مسیر فایل پروژه داده شود.** وقتی فایل را داخل Repo گذاشتی، مرجع Hermes همین `./TANKHOR_HERMES_HANDOFF.md` است. اگر فایل را در پوشهٔ دیگری گذاشتی، در اولین پیام فقط همان **مسیر واقعی قابل‌دسترسی از Hermes** را مشخص کن (مثلاً `./docs/handoffs/TANKHOR_HERMES_HANDOFF.md`). هیچ نیازی به Upload اسناد مخزن نیست.

**نقش عملیاتی Hermes:** از این به بعد Hermes می‌تواند *مستقیماً* کد، تست‌ها و Evidence را از Repository بخواند و در محدودهٔ مجوز فعلی با TDD کار کند. گفت‌وگوهای قبلی با ChatGPT و دستورهای OpenCode در این سند **تاریخچه** هستند. هیچ‌کدام مجوز کلی برای اصلاح تمام Repo، Commit یا بازکردن Restore Gate نیستند.

---

## 0. مهم‌ترین هشدار: سند حاضر «منبع رسمی پروژه» نیست

این فایل بازسازی دقیق و مفصل چیزی است که در **گفت‌وگوی قبلی با ChatGPT و گزارش‌های ایجنت** ثبت شده است. هنگام تهیهٔ آن دسترسی مستقیم به Working Tree لحظهٔ آخر نداشتیم؛ **اما Hermes در Session جدید باید فایل‌سیستم واقعی مخزن را خودش بررسی کند.** عبارت‌هایی مانند «طبق گزارش ایجنت»، «تصمیم Owner در چت» و «فرضیه» عامدانه‌اند. این سند نباید جایگزین مشاهدهٔ واقعی مخزن و تست‌ها شود.

**ترتیب مرجعیت برای Hermes هنگام مطالعهٔ Repository (با تأیید سلسله‌مراتب واقعی پروژه):**

1. محتوای واقعی و فعلی `./AGENTS.md`، `./docs/README.md` و فایل‌های مرجع محصولی که معرفی می‌کند؛
2. `./.specify/memory/constitution.md` با نسخهٔ جاری آن (در این گفتگو **v2.0.0** گزارش شده)؛
3. فایل‌های اصلی `./specs/001-admin-foundation/`: `tasks.md`, `spec.md`, `plan.md`, `data-model.md`, `research.md`, `contracts/*`, `quickstart.md`؛
4. کد واقعی، تست‌ها، Migrationها، Git diff و Evidenceهای اجراشده که Hermes مستقیماً از Workspace می‌خواند؛
5. این Handoff و گزارش‌های متنی ایجنت به‌عنوان زمینه و تاریخچهٔ تصمیم‌ها، نه جایگزین اثبات.

اگر میان این فایل و مخزن تضاد است، **Hermes باید تضاد را صریحاً اعلام کند؛ بی‌صدا یکی را انتخاب نکند**. مخصوصاً اجازه‌های قدیمی این چت ممکن است با دستورهای جاری Spec/Constitution تعارض پیدا کنند. در این صورت باید قبل از ادامه به Owner گزارش دقیق داده شود.

### 0.1. قرارداد مطالعهٔ این فایل

- **`VERIFIED-BY-REPORT`**: نتیجه‌ای که ایجنت قبلی با دستور/exit code گزارش کرده؛ به معنای اجرای فعلی Hermes نیست.
- **`SOURCE`**: متن/محدوده‌ای که از فایل `tasks.md` تاریخیِ قابل‌دسترسی خوانده شده؛ نسخهٔ جدید فایل دوباره بررسی شود.
- **`OWNER-DECISION`**: مجوز/سیاستی که طی گفت‌وگو در قالب OWNER AUTHORIZATION ارائه شده؛ اجراشدن آن تضمین نمی‌شود.
- **`BLOCKED`**: الزام ناتمام یا شاهد مفقود؛ نباید Pass/Complete نمایش داده شود.
- **`HYPOTHESIS`**: علت ممکن ولی آزمایش‌نشده؛ نباید Root Cause تلقی شود.

**اگر فقط سه چیز از این سند به چت جدید منتقل شوند:**

1. `T474` هنوز باز است؛ Fake Playwright یک مسیر OTP/TOTP را گذرانده، Real Playwright ثبت Passkey را با HTTP `401` رد کرده، و پنج Test Target Restore مانع کامپایل Workspace CI شده‌اند.
2. تنها کار فنی بعدی با اولویت بالا **تشخیص دقیق `401` با تستِ Seal → PostgreSQL Commit/Read → Reopen** است؛ اختلاف دقت نانوثانیه/میکروثانیه صرفاً فرضیه است.
3. Production Restore به دلیل نبود Journal خارجیِ WORM و عدم اثبات Reconciliation/Fencing/Authorization **باید بسته بماند**. Test X نه اجرا شده و نه Pass است.

---

## 1. دربارهٔ کاربر و شیوهٔ همکاری

کاربر یک مهندس نرم‌افزار مسلط به **Rust و Go** است که از بازبینی و اقدام در سطح Senior/Staff/Tech Lead، معماری Hexagonal، امنیت سخت‌گیرانه و تست‌های واقعی انتظار دارد. زبان گزارش و تحلیل عموماً **فارسی** است؛ شناسه‌ها و دستورات فنی می‌توانند انگلیسی باقی بمانند.

**نقش گذشته و نقش جدید متفاوت‌اند:** در چت قبلی، ChatGPT گزارش‌های STOP و Checkpoint ایجنت OpenCode/Spec Kit را بررسی می‌کرد و مجوزهای محدود Owner تهیه می‌کرد. اکنون **Hermes Agent با دسترسی مستقیم به Working Tree اجرا می‌شود**؛ پس باید:

- خودش اسناد حاکم، کد، تست، Diff و Evidence را با مسیر واقعی فایل‌ها بخواند؛
- صحت/اعتبار گزارش‌های تاریخی را با Snapshot فعلی بررسی کند و از حافظهٔ این فایل به‌جای کد استفاده نکند؛
- میان «Setup»، «Compile-only RED»، «Behavioral RED»، «GREEN»، «Browser Acceptance» و «Production evidence» تمایز بگذارد؛
- در **محدودهٔ آخرین مجوز Owner** (تشخیص Test-first خطای Real WebAuthn `401`) اقدام کند؛ اجازهٔ گستردهٔ پیاده‌سازی Restore یا تغییر Governing Documents ندارد؛
- قبل از Production Edit، آزمونِ لازم و RED معتبر را ثبت کند؛ با Root Cause ثابت‌شده Minimum Fix بنویسد و GREEN/Regression واقعی اجرا کند؛
- در تعارض منابع، نیاز به Migration/Port/Contract جدید خارج از Scope، یا Blocker امنیتی، صریح STOP و گزارش دهد؛
- هیچ فایل مخزن را از کاربر برای Upload نخواهد؛ آن را مستقیماً از Workspace بخواند؛
- تست‌ها، وضعیت Gate، ۴۹۱ شناسهٔ Task و تغییرات مشروع Git را حفظ کند.

برای اطلاعات فنی متغیر می‌تواند از منابع رسمی معتبر تحقیق کند، اما **حقیقت Repository فقط از فایل‌ها و خروجی‌های واقعی همان محیط می‌آید**. اگر دسترسی اینترنتی Hermes موجود نیست، آن را وانمود نکند و اولویت را به Local Evidence بدهد.

**سبک مطلوب گزارش:** نتیجهٔ مستقیم، شواهد با Command/Exit، فایل‌های تغییریافته، تفکیک واقعیت از فرضیه، محدودیت و اقدام بعدی. بدون چاپلوسی، Fake Pass، مخفی‌کردن Failure یا ادعای بی‌پایه.

---

## 2. معرفی پروژه و محدودهٔ Feature 001

**نام محصول:** Tankhor / تن‌خور. **زیرپروژه:** `Admin Foundation` در `specs/001-admin-foundation/`. Stack اصلی Rust با Cargo Workspace. موضوع این Feature، **بنیان امن Console مدیریت** است، نه کل محصولِ خرید/کیف پول/پردازش تصویر/ویدئو.

### 2.1. امکاناتی که Foundation باید واقعاً فراهم کند

- Bootstrap امن اولین ادمین با مجوز Operator؛
- مدیریت Admin eligibility، دعوت، بازیابی/Revocation؛
- ورود ادمین: **Phone/SMS OTP به‌عنوان عامل اولیه + Passkey یا TOTP به‌عنوان عامل دوم**؛
- Session مدیریتی مستقل و محدودیت Proofهای میانی؛
- Cookie/CSRF/Origin/Replay/Expiry/Epoch/Session binding؛
- پروتکل واقعی WebAuthn با Verifier امن؛
- صفحات SSR با HTML Template، فارسی/انگلیسی، حالت Light/Dark/System؛
- مدیریت ده Setting کران‌دار، Draft/Preview/Review/Approval/Publish/Rollback و تاریخچه؛
- Audit غیرقابل‌دستکاری و پابرجا در تراکنش‌های حساس؛
- شش Feature Flag خاموش و تحویل‌نشده؛
- Fake و Real Backend با Port/Adapter مجزا، گیت‌ها، E2E/axe، SQLx و CI؛
- Release Readiness صادقانه: امکانات سایر Featureها تا زمان تحویل به دروغ «آماده» نشان داده نشوند.

### 2.2. معماری و مرزهای ممنوعه

طبق `plan.md` تاریخی و گفت‌وگو:

- `crates/admin`: Domain / Application / Ports؛ Business Logic؛
- `crates/kernel`: انواع پایه/Clock/ID/UnitOfWork؛
- `crates/infra-postgres`: SQLx/Migration/Real Persistence؛
- `crates/infra-auth`: WebAuthn، TOTP، Encryption، Token/Secret Protection و Real Authenticator؛
- `crates/infra-sms`: Kavenegar، SMS.ir و Protocolهای پیامک؛
- `crates/web`: HTTP، Template، Asset و تعامل User؛ **نباید مستقیماً Credential یا Repository را تأیید/مدیریت کند**؛
- `crates/worker`: Workerها؛
- `crates/testkit`: Mock/Fake/Fixture/Contract؛
- `crates/app`: Composition Root و Executableهای `serve`, `worker`, protected provisioning؛
- `e2e/`: Playwright/axe، Fixture Runner، Browser Tests؛
- `scripts/`, `.github/workflows/`, `deploy/`: Gateها و انتشار.

**الزامات معماری:** Hexagonal؛ adapter-to-adapter dependency ممنوع؛ ۱۶ Port ثبت‌شده در برنامهٔ Feature؛ ۴۷ سناریوی AC، ۳۸ FR و ۹ Outcome در طرح تاریخی؛ Testkit Fake و Real Adapter Shared Contract؛ Application-owned UoW؛ audit failure نباید موفقیت بدون Audit بدهد؛ CI profileها باید واقعاً تست اجرا کنند، نه صفر تست را Pass حساب کنند.

### 2.3. محدودهٔ API

در گفت‌وگوی قبلی کاربر خواسته بود در آینده علاوه بر SSR، JSON API برای Frontend بیرونی (مثلاً React) هم داشته باشد. **Feature 001 فعلی عمداً JSON Auth/Management API عمومی را اضافه نمی‌کند**. Swagger در `/api/docs` و OpenAPI زیر `/api/v1/openapi.json` وجود دارد، اما صرفاً وجود Swagger به معنی آماده‌بودن API مدیریت نیست. برای API جداگانه نیاز به Spec مستقل و مجوز جدید است. **در T474 نباید API مدیریتی جدید اختراع شود.**

### 2.4. شش Feature Flag کانونی

این اسامی را دقیق و بدون تغییر نگه دار:

```text
partner_widget_api
percentage_rollout
per_user_usage_limits
ticketing
external_notifications
paid_share_billing
```

هر شش باید **OFF** و **Not Delivered** بمانند؛ Stub/Override مخفی یا Force Enable مجاز نیست. Flag به معنی تحویل قابلیت نیست.

---

## 3. وضعیت رسمی فعلی تسک‌ها

**آخرین وضعیت گزارش‌شده در ۲۰۲۶-۱۱-۲۳:**

| محدوده | وضعیت گزارش‌شده | توضیح |
|---|---|---|
| `T001–T467` | قبلاً تکمیل‌شده طبق گزارش‌های سابق | جزئیات باید با `tasks.md` فعلی تطبیق شود |
| `T468` | Complete | Fake executable integration RED driver |
| `T469` | Complete | Fake Console Serve و Composition واقعی/ساختگی |
| `T470` | Complete | SQLx workspace offline metadata preparation |
| `T471` | Complete | SQLx freshness + locked offline gate |
| `T472` | Complete | Pinned Playwright/browser installation and smoke |
| `T473` | Complete | Pinned local axe install and smoke |
| **`T474`** | **INCOMPLETE / first unchecked** | Fake/Real browser fixture, Security/Build blockers |
| `T475` | NOT STARTED | J5 full real/fake browser acceptance |
| `T476–T491` | NOT STARTED (در گزارش‌های اخیر) | Accessibility, gates, docs, deploy, final checkpoint |

**حفظ شده:** ۴۹۱ Task ID منحصربه‌فرد؛ تغییر شمارش/شماره‌گذاری/حذف ممنوع.

> توجه: متن `tasks.md` که از نسخهٔ تاریخی بررسی شد در بسیاری از قسمت‌ها `[ ]` داشت؛ نسخهٔ واقعی فعلی Repository است که وضعیت Checked را تعیین می‌کند. ادعاهای فوق از گزارش‌های ایجنت می‌آیند.

### 3.1. متن دقیق مسئولیت T474 از `tasks.md` تاریخی

```text
T474 Setup: prepare isolated fake/real projects and synthetic
crypto/SMS fixtures in e2e/fixtures.ts and e2e/playwright.config.ts;
verify loopback services, outbound denial, virtual authenticators
and cleanup separately before acceptance. No app source or
authentication bypass changes.
```

این متن مهم است: **T474 در اصل Setup بوده**. اصلاحات Application/Restore که بعداً مجاز شدند استثناهای مشخص Owner بودند؛ نباید آن‌ها را به معنای مجوز بی‌قید برای تغییر کل معماری گرفت.

### 3.2. متن مسئولیت T475

`J5_foundation_safe_change_and_recovery` در `e2e/admin-foundation.spec.ts`؛ **همان سناریو در هر دو Backend** با OTP + Passkey/TOTP، جداسازی Safe Draft/Live، Preview، Approve، Publish، Audit، Rollback، بازیابی ادمین دیگر، رد Cookie قدیمی، اثر نامعلوم Lifetime و شش Flag خاموش. اگر نقص رفتاری پیدا شد، Layer-appropriate RED و اصلاح کمینه؛ **نباید Failure مصنوعی ساخت.**

---

## 4. تاریخچهٔ پیشرفت قبل از T474

### 4.1. فازهای سابق در یک نگاه

- Feature 001 از آغاز شامل دستورالعمل `AGENTS.md`، TDD سخت‌گیرانه، Spec Kit و معماری Port/Adapter بوده است.
- Phase 3 تا T274: سرویس‌های BootstrapAdmin، GetEnrollment، Request/Verify OTP، Passkey/TOTP، Session/Recovery/Invite، HTTP Console، Real/Fake Composition؛ گزارش T274 Completion وجود دارد. قبل از آن یک STOP روی `RUSTSEC-2023-0071` در زنجیرهٔ `webauthn-rs → crypto-glue → rsa` رخ داد و استثنای کوچکِ مشخص Owner بعداً با علت «RSA فقط Public-Key Verification، نه Private-Key Operation» ثبت شد؛ هیچ Ignore سراسری مجاز نبود.
- مراحل Settings/Review/Publication/Audit/Flags پیشرفت کردند؛ Phase 7 حوالی T458 و Phase 8 T459–T467 در گزارش‌های پیشین انجام شده بود.
- Phase 8 برای شش Flag، Regression Mock/Fake/Real/HTTP و FA/EN × Theme matrix بود؛ هر شش OFF/Not Delivered باقی ماندند.
- هنگام ورود به Phase 9، T468–T473 تکمیل شدند.

### 4.2. T468/T469 — Debug Fake Serve و ساختار واقعی اجرا

گزارش‌های قبلی ایجنت:

- Fake executable بدون `DATABASE_URL`، S3/MinIO و Vendor credentials بالا آمد، outbound network بسته بود.
- User flow واقعی HTTP: OTP send/verify → Proof اولیه هنوز Management را باز نمی‌کند → TOTP factor → Management/Settings/Flags/Audit قابل دسترسی → Sign-out و رد Cookie قدیمی.
- Fake و Real باید Composition Group یکپارچه داشته باشند، نه Mix کردن Adapterها.
- برای Production، Peer/Ingress Trust طراحی شد: TLS در Proxy معتبر؛ `X-Real-IP` فقط از Peer صراحتاً Allowlisted، نه اعتماد کور به X-Forwarded-For؛ fail closed در نبود Header/Peer معتبر؛ در Debug loopback از Socket Peer استفاده می‌شود. Rate limit هم برای Phone و IP واقعی اعمال می‌شود. **استقرار واقعی TLS Proxy به‌صورت Production تأیید نشده بود.**
- قبلاً 365/365 CI، 71/71 Integration، Python 25/25 و سایر Gateها در یک Checkpoint گذشته Pass بودند؛ این اعداد **وضعیت فعلی نیستند**.

### 4.3. T470/T471 — SQLx

- workspace-wide `cargo sqlx prepare` و `prepare --check` با Fully Migrated PostgreSQL fixture انجام شد.
- ابتدا حدود ۹ Migration و ۱۰۲ فایل Query Metadata گزارش شدند؛ پس از تغییرات OTP، Migration `0011_otp_attempt_retention.sql` و ۱۱ Migration گزارش شد. **وضعیت فعلی Migration و `.sqlx` باید دوباره از Repo خوانده شود.**
- SQLX_OFFLINE=true برای Locked Workspace Validation؛ Freshness Gate آنلاین در جای مناسب.
- در تغییر Schema، Checkpoint قدیمی کافی نیست؛ prepare/freshness باید مجدداً اجرا شوند.

### 4.4. T472 — Browser و Playwright

- `@playwright/test` دقیقاً `1.65.1`.
- Chromium Headless Shell: Revision **1255**، Chromium Version **159.0.8154.6**.
- مسیر cache مورد استفاده: `/tmp/opencode/tankhor-pw-browsers`.
- ابتدا دانلود Chrome for Testing با Timeout/`ECONNRESET` مشکل داشت؛ Installer رسمی `npx --no-install playwright install chromium --only-shell` در نهایت موفق شد.
- در گزارش بسیار اخیر، Browser از Cache حذف شده بود؛ اولین دانلود Timeout شد، Retry رسمی Revision 1255 را نصب کرد و هفت Browser Test بعدش Pass شدند. **Cache موقتی است؛ وجود فایل در Session آینده فرض نشود.**
- ابزار نصب/Browser missing = Setup Problem، نه Behavioral RED.

### 4.5. T473 — axe

- `@axe-core/playwright@4.14.0` به‌عنوان Exact `devDependency`.
- Lockfile دارای `axe-core@4.14.1`.
- `npm ci --offline --ignore-scripts --no-audit --no-fund`: exit 0؛ `npm ls --all`: exit 0.
- `npx --no-install playwright test setup/axe-local.spec.ts`: 1/1 pass.
- تحلیل Document محلی با Chrome و Network Offline: Rule مربوط به Title pass، صفر Violation، صفر HTTP Request.
- این فقط **Tool Setup** است؛ پذیرش WCAG/axe روی App واقعی متعلق به T482 است.

## 5. روند دقیق T474: کشف نقص‌ها و مجوزهای مرحله‌به‌مرحله

این فصل تاریخچهٔ **گزارش ایجنت → تحلیل → OWNER AUTHORIZATION** را به ترتیب بازسازی می‌کند. جداگانه خواندن آن مهم است چون چندین تصمیم Restore در اصل توسعهٔ Scope یک تسک Setup بودند؛ بعضی تصمیم‌ها هنوز هیچ Implementation ندارند.

### 5.1. اولین مانع: Fake Adapter با WebAuthn مرورگر سازگار نبود

پس از T473، ایجنت با Virtual Authenticator واقعی Chromium امتحان کرد:

- تست اولیه با IP-literal به دلیل `SecurityError: This is an invalid domain` شکست Setup خورد؛ استفاده از `localhost` رفع کرد؛ 1/1 با Teardown موفق؛
- `crates/testkit/src/fakes/admin_authenticator.rs` به جای Options استاندارد WebAuthn، بایت‌های مبهم Fixture تولید می‌کرد و فقط Synthetic Response خودش را قبول می‌کرد؛
- `crates/web/static/passkey.js` از Browser WebAuthn API واقعی و JSON Standard استفاده می‌کرد؛
- بنابراین Fake نمی‌توانست Browser-signed Assertion را بپذیرد.

**OWNER-DECISION:** اصلاح Test-first Fake Adapter و Fixture Composition مجاز شد، به شرط Options استاندارد، اعتبارسنجی واقعی Signature/Challenge/RP ID/Origin/UV/Purpose/Browser/Replay و استفادهٔ مجدد از Verification معتبر، نه Verifier دست‌ساز یا `credential-id exists => accept`. این اصلاح در آخرین گزارش **هنوز به نتیجهٔ کامل browser-compatible Fake Passkey نرسیده**؛ Fake فعلی با TOTP Pass شده، اما Options آن همچنان opaque هستند.

### 5.2. مانع دوم: خود `passkey.js` دو باگ داشت

ایجنت دریافت:

1. `challenge` از سطح بالای JSON خوانده می‌شد، در حالی که سرور `publicKey.challenge` می‌داد؛
2. هر دو صفحه از `navigator.credentials.get()` استفاده می‌کردند؛ **ثبت** نیاز به `create()` و Attestation دارد و **ورود** به `get()` و Assertion نیاز دارد.

**شواهد RED → GREEN گزارش‌شده:**

- قبل از اصلاح، دو Chromium Test با `Cannot read properties of undefined (reading 'replace')` fail شدند؛
- پس از اصلاح، Registration با `navigator.credentials.create()` و Attestation، و Sign-in با `navigator.credentials.get()` و Signed Assertion، موفق شدند؛
- Real Verifier در Harness محلی هر دو را پذیرفت؛
- Test Suite گسترش‌یافته 6/6، شامل Missing Challenge، Malformed Options، Cancellation و Unsupported Browser؛ بدون مشاهدهٔ CSP Violation یا Off-Origin Request؛
- فایل‌ها: `crates/web/static/passkey.js`، دو Template، `crates/web/tests/passkey_browser_pages.rs`، `crates/infra-auth/examples/browser_contract.rs` (Test Peer)، `e2e/setup/bridge-browser.spec.ts`؛
- Evidence: `specs/001-admin-foundation/evidence/t474-webauthn.md`.

**محدودیت:** این Tests، Finish Handler Console را با Session معتبر Real PostgreSQL کامل نکرده بودند. **آخرین گزارش هم وجود یک HTTP 401 واقعی را نشان می‌دهد**؛ پس Harness Bridge Pass به معنای E2E Pass نیست.

### 5.3. مانع سوم: مسیر OTP فقط SignIn Proof صادر می‌کرد

بعد از WebAuthn Bridge، ایجنت گزارش کرد:

- OTP Request/Verify Handlerهای موجود برای SignIn تعریف شده بودند؛
- دعوت یا Recovery ادمین برای `GetEnrollment` به **Enrollment-purpose proof** نیاز داشت؛
- بنابراین کاربر دعوت‌شده نمی‌توانست واقعاً از Browser به Ceremony ثبت Passkey برسد.

**OWNER-DECISION:** اصلاح Test-first `crates/web/src/console/auth.rs` و Focused HTTP Tests مجاز شد؛ `Enrollment` فقط با Protected Authorization موجود و فعلی (Invitation/Recovery/Initial Provisioning)؛ Intent مرورگر به‌تنهایی Authority نیست؛ SignIn/Enrollment Proof غیرقابل‌جایگزینی؛ Browser/Target/Session/Stage/Epoch/Expiry/Replays مهم؛ Generic OTP Responses و No-Store/CSRF/Origin حفظ شوند.

**شواهد RED مهم:**

- تست‌های `authorized_invitation_otp_handoff` و `authorized_recovery_otp_handoff` با Cookie مرورگر و CSRF معتبر، Generic `303` + `Cache-Control: no-store` دریافت کردند؛ اما برای ادمین مجاز **صفر SMS Submission** ثبت شد، نه یکی؛
- Run ID: `b06191e9-4ef8-4aa6-a996-840a5f3be791`؛ `0 passed, 2 failed, 2 filtered out`, Exit 100؛
- این Failure یک **Behavioral RED واقعی** برای Flow بود.

### 5.4. مانع چهارم: Timing Enumeration در ارسال هم‌زمان SMS

ایجنت متوجه شد در RequestAdminOtp فعلی:

- Request نامعتبر سریع بعد از Limit/Identity Checks برمی‌گردد؛
- Request مجاز باید منتظر SMS Provider، Fallback احتمالی و Transaction ثبت Outcome بماند؛
- یکسان‌بودن Status/Redirect، Side Channel زمان پاسخ را برطرف نمی‌کند.

**OWNER-DECISION:** مدل **Durable Async Acknowledgment**:

1. HTTP Valid Request → CSRF/Origin/IP/Rate Limits؛
2. ثبت **Durable Work** به‌صورت Committed در DB؛
3. پاسخ Generic `303 no-store` قبل از SMS Provider؛
4. Worker مستقل به‌کمک Application Service مسئول eligibility check، OTP issuance، Provider call، Fallback، Outcome، Retry/Unknown و Cleanup؛
5. هیچ `tokio::spawn` رهاشده یا Fire-and-Forget؛
6. برای Requestهای فاقد مجوز باید Intake مسیر قابل‌مقایسه داشته باشد و در Worker قبل از Sending Eligibility بررسی شود؛
7. Production work در Restart عادی باید پابرجا بماند؛
8. Migration حداقلی در صورت نیاز صریحاً اجازه داده شد؛ بدون Broker عمومی جدید و بدون plaintext OTP at rest؛
9. «Provider accepted» به معنی handset delivered نیست؛ Timeout می‌تواند `UNKNOWN` باشد؛ exactly-once external SMS ادعا نشود.

**نکتهٔ معماری:** این تصمیم Scope را فراتر از T474 Setup برد. دیگر فقط HTTP Handler Refactor نبود؛ Outbox/Worker/Persistence/Recovery هم درگیر شد. نباید آن را به عنوان الزام صریح متن اصلی T474 معرفی کرد.

### 5.5. مانع پنجم: Data Retention تلاش‌های Provider

ایجنت گزارش کرد `provider_attempt` می‌تواند از طریق `otp_challenge` به ادمین منتسب باشد، حتی اگر Phone/OTP در همان رکورد نباشد. PRD تنها **Backup Retention = 30 روز** داشت، نه Policy مشخص Operational SMS Attempt.

**OWNER-DECISION جدید (نه الزام قبلی Spec):**

```text
Identifiable provider-attempt link:
  unlink by the earlier of:
    final/terminal disposition + 24h
    OR OTP challenge expiry + 72h

Individual attempt rows after deadline:
  delete identifying links, message IDs, indirect correlations,
  exact per-attempt timestamps and recoverable secrets.

Truly anonymised aggregated provider metrics:
  retain 90 days from the end of UTC reporting day.

Backup retention:
  independent 30 days, per pre-existing product policy.

Security audit:
  protected append-only; no deletion/rewriting.
```

Final/Terminal شامل Provider Accepted، Definitive Failed، Expired، یا Terminal UNKNOWN بدون Retry مجاز است. اگر هنوز Pending باشد، در مهلت قطعی باید Expiry/Terminalize و Cleanup شود؛ OTP بعد از انقضا نباید ارسال شود. محدودیت Rate Limit state مطابق Security Policy مستقل حفظ شود.

**شواهد TDD:**

- تست `terminal_attempt_retention_contract` در Fake و PostgreSQL اضافه شد؛ نخست به خاطر Interfaceهای موجودنبود (`ProviderSlot`, `begin_attempt`, `finish_attempt`, `clean_delivery`) Exit 101/zero tests → **Interface Compile RED نه Runtime Behavior**؛
- سپس تست در Fake و PostgreSQL GREEN شد: Outcome دقیقاً ۱ میکروثانیه قبل از `terminal + 24h` Linked و در خود Cutoff Unlinked؛ Security Challenge سالم؛ Rollback و تکرار Cleanup درست؛
- Migration `0011_otp_attempt_retention.sql`، Port و Adapter و SQLx Metadata اصلاح شد؛
- بعضی Checkpointها 190/190 Fake Tests، App 10/10 و SQLx با ۱۱ Migration Pass گزارش شدند. اعداد به آخرین Build تعمیم داده نشوند.

### 5.6. مانع ششم: Restore دیتابیس می‌تواند SMS تکراری ارسال کند

سناریو:

1. Snapshot شامل Pending SMS است؛
2. پس از Snapshot، Worker SMS را فرستاده است؛
3. Database Restore به Snapshot، Outcome جدید را از دست می‌دهد و همان SMS Pending می‌شود؛
4. Worker جدید ممکن است SMS را دوباره بفرستد.

**OWNER-DECISION:** Restore شناخته‌شده باید از Restart عادی جدا باشد:

- Restart عادی → valid persisted Pending work دوباره قابل Claim/Send؛
- Restore شناخته‌شده → Public Intake و Senders خاموش، Old Workers fenced، تمام Work و Challenge و Temporary Proof بازیابی‌شده Invalidated، Cleanup، Verify، سپس تصمیم مستقل دربارهٔ Reopen؛
- صرفاً `restored=true` داخل خود DB بازیابی‌شونده قابل‌اعتماد نیست؛ External Restore Gate لازم؛
- Expired/Superseded/Unknown Outcome منضبط؛ هیچ ادعای Exactly-once ارسال بیرونی؛
- عملیات باید Idempotent و Fail Closed باشد.

**شواهد:**

- Paired PostgreSQL Test: یک Pending Snapshot بعد از Restart عادی Deliver شد؛ Worker تازه بعد از Restore با **External Gate CLOSED** از Startup امتناع کرد؛
- اول با Failure `restored worker did not refuse closed-gate startup` RED شد، سپس 1/1 GREEN (3 filtered)؛
- Production listener جداگانه اول بدون Gate درست Launch می‌شد؛ بعد از اصلاح Startup Guard، 1/1 pass (5 filtered)؛
- Real-Worker Test پس از Wire کردن Standalone Worker به Service: HTTP Process work را Commit و Exit کرد، Worker جداگانه به loopback SMS provider ارسال کرد؛
- تست دو Worker که هنگام Provider response Pending متوقف شدند، در پنجرهٔ مشاهدهٔ ۳ ثانیه‌ای فقط یک Send دید؛ **این exactly-once را ثابت نمی‌کند**؛
- **محدودیت قطعی:** Startup Gate، Worker قبلاً درحال‌اجرا را Fence نمی‌کند؛ ممکن است SMS درحال ارسال قبلاً پذیرفته شده باشد. Restore reconciliation و safe reopening انجام نشده‌اند.

### 5.7. مانع هفتم: Restore می‌تواند ادمین لغوشده را زنده کند

کد `VerifyConsoleAccess::execute` در `crates/admin/src/application/console_access.rs#L38-L56` (طبق Source Finding ایجنت) Session را با Admin State از **همان DB** می‌سنجد. اگر بعد از Snapshot، Session و Epoch لغو شده باشند، Restore می‌تواند هر دو را به وضعیت قبل برگرداند و Cookie هنوز زمان‌دار را معتبر نشان دهد.

**OWNER-DECISION برای Production Restore:**

- تمامی Restored Full Sessions، Restricted Proofها، OTPها، Pending Invitation/Recovery، WebAuthn Ceremonies و Restored Factors باید قبل از Reopen Disabled/Invalidated شوند؛
- صرفِ Increment کردن Restored `security_epoch` کافی نیست؛ Highest Historical Epoch ممکن است از دست رفته باشد؛
- Authority واقعی ادمین‌ها باید با **تأیید خارج از Restored DB** توسط Owner/Security Operator مشخص شود؛
- Fresh OTP + Fresh Passkey/TOTP برای بازفعال‌سازی لازم؛
- Old Passkey/TOTP/Cookie نباید به Session جدید تبدیل شوند؛
- Global Restore State Reconciliation بدون تغییر Audit تاریخی؛
- Production Gate تا اثبات همهٔ این موارد Closed بماند.

**وضعیت:** این موارد عمدتاً **تصمیم و Test Design** هستند؛ Real Old-Session/Old-Credential Denial هنوز تست اجرایی موفق ندارد.

### 5.8. مانع هشتم: Bootstrap اول پس از Restore به بن‌بست خورد

- `BootstrapAdmin` فقط Registry واقعاً **خالی** را قبول می‌کند؛ حتی اگر همهٔ ادمین‌های Restored غیرفعال باشند، Registry خالی نیست؛
- `RecoverAdmin` به Admin دیگری با Full Session معتبر نیاز دارد؛ بعد از Global Invalidation هیچ Full Sessionی نداریم؛
- بنابراین هیچ‌کدام نباید تضعیف شوند.

**OWNER-DECISION:** سرویس جدید و فقط مخصوص Restore با نام پیشنهادی `RestoreAuthorizeEnrollment` که:

- مستقل و خارج از Restored DB یک Approval معتبر/امضاشده برای **یک Restore Generation، یک DB و یک Target Admin** دریافت می‌کند؛
- فقط **Restricted Fresh Enrollment Authorization** می‌سازد؛ Full Session، Manage Console، Recovery برای بقیه یا Public Emergency Login نمی‌دهد؛
- Approval حتماً Target/Scope/Expiry/Operator/Restore Generation/Database identity دارد؛
- OTP و Factor جدید همچنان لازم؛
- `BootstrapAdmin` empty-registry rule و `RecoverAdmin` independent-admin rule تغییر نکنند؛
- Operator CLI محافظت‌شده، نه Public API؛
- Grant + Audit در App DB اتمیک، Registry-independent replay prevention؛
- Production Restore Gate Closed.

**شواهد Compile RED:**

- Mock/Fake/PostgreSQL Missing Approval Tests با `unresolved import admin::application::restore_authorize_enrollment` Exit 101، Zero tests؛
- CLI mismatch target: Ed25519 Fixture Signature ساخته و Verify شد، اما Command `unsupported command`، 1 failed Exit 100؛ این **محدودیت Command وجودنداشته** را ثابت کرد، نه Denial واقعی Target mismatch؛
- هنوز GREEN مربوط به RestoreAuthorizeEnrollment وجود ندارد.

### 5.9. مانع نهم: Finish Enrollment خودش Full Session می‌سازد

ایجنت در Source Inspection یافت `FinishPasskeyEnrollment` و `FinishTotpEnrollment` عموماً Full Session را در همان Credential Transaction ایجاد می‌کنند. در Restore-only Maintenance این مجاز نیست.

**OWNER-DECISION:** حالت صریحِ Server-authorized `finish_maintenance` یا معادل آن که **اصلاً Full Session Persist نکند**، نه صرفاً حذف `Set-Cookie`. فقط Credential جدید و Audit با Permission محدود؛ Normal Enrollment بدون تغییر؛ هرگونه Query/Header/Browser Intent بدون Validation نباید حالت Maintenance را فعال کند.

**شواهد:** تست‌های Fake برای Passkey/TOTP Finish Maintenance نوشته شدند و Compile RED با `RestoreGrant`, `FakeState::restore_enrollment_grants`, `finish_maintenance` (هر دو Finisher)، Exit 101/zero executed؛ **هنوز هیچ Runtime GREEN و Zero Session Persist Evidence وجود ندارد**.

### 5.10. مانع دهم: Approval Signature برای جلوگیری از Replay کافی نیست

Ed25519 ثابت می‌کند Approval را Operator معتبر امضا کرده، اما مصرف‌شدن آن را ثابت نمی‌کند؛ Rollback Registry ممکن است `consumed=true` را حذف کند، در حالی که امضا هنوز معتبر است.

**OWNER-DECISION اولیه:** PostgreSQL Recovery Registry مستقل از Application DB، با:

- PostgreSQL Instance/Cluster مستقل، Storage و Restore Lifecycle جدا، Privileged Access فقط Operator؛
- Restore Generation و Approval ID و Consumption History؛
- `consume` باید **قبل از Application Grant** Commit شود؛
- اگر Registry Consumption قطعی ولی App Grant نامطمئن شد، Approval برای همیشه Spent و Gate Closed تا Reconciliation؛
- هرگز ادعای Distributed Atomic Transaction بین DBها نشود؛
- Database دیگر در همان Cluster به‌تنهایی کافی نیست چون PITR می‌تواند Cluster را به عقب ببرد.

**شواهد:** Two-Cluster PostgreSQL Fixture نشان داد وقتی App DB Restore می‌شود، Registry Marker مستقل باقی می‌ماند؛ اما وقتی **خود Registry** به Snapshot قدیمی برگردد، Marker ناپدید می‌شود. `python3 crates/app/tests/support/registry_storage_boundary.py`: Exit 0؛ این Test فقط Storage Boundary و Inert Marker بود، نه Replay Protection نهایی.

### 5.11. مانع یازدهم: Same-generation Rollback خود Registry

ایجنت درست تشخیص داد: نه افزایش Generation و نه Signature به‌تنهایی Silent Rollback در **همان Generation** را تشخیص نمی‌دهد؛ شاید Approval بعد از Snapshot مصرف شده باشد و Registry مصرف را فراموش کند.

**OWNER-DECISION نهایی برای Trust Boundary:** یک **Independent, append-only, rollback-resistant WORM Approval Journal** که در اختیار Security Owner/Recovery Coordinator است، خارج از Restore Domain هر دو PostgreSQL Cluster. Recovery Registry فقط Operational Coordinator/Projection است و **Journal** مرجع معتبر مصرف‌شدن Approval.

ترتیب الزامی:

```text
1. External gate CLOSED + old senders fenced
2. Verify signed approval, restore generation, database and target
3. Atomically reserve approval ID in independent immutable journal
4. Confirm durable journal reservation
5. Commit consumption in independent PostgreSQL recovery registry
6. Create target-scoped enrollment authorization in application DB
7. Commit authorization + security audit atomically
8. Keep Production Restore Gate CLOSED
```

اگر Journal Reservation موفق و یکی از مراحل بعد Fail/Unknown شد، Approval همچنان Spent می‌ماند؛ Blind Retry ممنوع، Operator باید Reconcile کند. عدم دسترسی/تعارض/عدم قطعیت Journal => Fail Closed. Journal نباید به صورت DB معمولی، Local File، Hash Chain صرف، یا Developer MinIO جعل شود.

**Implementation example پیشنهادی:** S3 Object Lock `COMPLIANCE` در حساب/باکت مستقل، به همراه Versioning، Conditional First Create، عدم مجوز Delete/Delete Marker و Verify Version History. **این فقط مثال پیاده‌سازی است**؛ S3-compatible MinIO عادی برابر با WORM تضمین‌شده نیست، AWS حقیقی هم در این پروژه Provision نشده.

**OWNER-DECISION سیاست اولیه Journal:** Consumption Tombstoneها تا زمان اعتبار هرگونه Replay ممکن نگهداری شوند؛ در پرامپت سابق به صورت «indefinite retention until separate owner decision» بیان شد. با سیاست SMS Metrics 90 روزی اشتباه نشود.

### 5.12. مانع دوازدهم: WORM Resource وجود ندارد و Test X اجرا نشده

گزارش ایجنت:

- فقط Developer MinIO دیده شد؛ هیچ WORM Namespace مستقل، Recovery Coordinator یا دسترسی Protected Provision نشده؛
- Configuration Inspection بدون خواندن Secrets و بدون درخواست External Endpoint؛
- **Test X اجرا نشد**؛ فقط Two PostgreSQL Storage Marker Test نشان داد Registry Rollback می‌تواند State را پاک کند؛
- برای Resume آن باید Security Owner یک Synthetic-Test Namespace با Permanent Retention و غیرمحرمانه Account/Bucket/Region/IAM role references تعریف کند؛ Credentialها در چت فرستاده نشوند؛
- WORM + Live Registry Rollback Test به صورت Production Evidence وجود ندارد.

**Test X موردنظر:** Signed Approval reserve → Registry Snapshot rollback to before spend → Fresh Operator Process → Query immutable journal → refuse same approval **before any Application Mutation** → Gate Closed.

### 5.13. تصمیم اصلاح Scope پس از بزرگ‌شدن T474

وقتی WORM خارجی موجود نبود، در همین چت تصمیم گرفتیم:

- **Workstream A**: T474 را برای هدف اصلی، **Fake/Real Playwright Setup** ادامه دهیم؛
- **Workstream B**: Production Restore/WORM/First Admin/Maintenance/Fencing در Release Readiness **Blocked** بماند؛
- T485/T486 در آینده باید این مسائل را صریحاً Blocker کنند؛ در زمان فعلی Checker/Workflow هنوز ساخته نشده بود؛
- بدون حذف، `#[ignore]` یا Fake Pass کردن Restore Tests؛
- **اگر ابهام Scope و CI مانع Completion شد، T474 همچنان Unchecked** و Owner باید یک تغییر رسمی و Traceable انجام دهد؛ صرف جابه‌جایی کلامی الزام کافی نیست.

**هشدار به Session جدید:** این تصمیم تقسیم Workstream به معنی اصلاح رسمی `tasks.md`، حل پنج Test Target یا تغییر اتوماتیک Release Gate نبود. نباید بگوییم Restore Tests اکنون «اختیاری» شده‌اند. جدیدترین گزارش تأیید می‌کند همان پنج Target هنوز کل Workspace CI را می‌شکنند.

## 6. آخرین مسیر عملی T474: راه افتادن دو Playwright Project، ولی Real Passkey Finish = 401

بعد از تقسیم Scope، ایجنت ادامه داد:

### 6.1. گزارش پیش از آخرین Checkpoint

- Fake Executable HTTP Journey (OTP → TOTP → Protected Management → Sign-out → Revoked Cookie Denial) در شبکهٔ Outbound-Denied: `1 passed, 5 filtered`؛
- Real PostgreSQL Worker Delivery (HTTP process exit + separate worker + Synthetic SMS): `1 passed, 3 filtered`؛
- Isolated Browser Bridge + axe Setup: `7 passed`؛
- پنج Restore Tests همچنان Workspace را در `cargo test --no-run` با Exit 101 می‌شکستند؛ `cargo nextest` با Name Filter این را حل نمی‌کند چون مشکل در Compile است؛
- Chromium Headless Shell Revision 1255 پس از Cache Miss با Official Installer مجدداً نصب شد؛
- Restore Tests به‌طور صحیح دست‌نخورده ماندند.

### 6.2. آخرین گزارش دقیق ایجنت — Snapshot اصلی برای Session جدید

**تاریخ زمینه:** ۲۰۲۶-۱۱-۲۳؛ **تسک:** T474 INCOMPLETE.

| اجرا | خروجی واقعی گزارش‌شده | آنچه ثابت می‌کند | آنچه ثابت نمی‌کند |
|---|---|---|---|
| `python3 e2e/run-backend.py fake` | **`1 passed`, Exit 0** | Chromium پین‌شده، Formهای واقعی، Synthetic OTP، TOTP و دسترسی به صفحهٔ Audit محافظت‌شده در Fake Executable | Fake WebAuthn Passkey Browser Validation؛ سناریوی کامل T475؛ هر گونه Production Restore |
| `python3 e2e/run-backend.py real` | **`1 failed`, Exit 1** | Real App + Worker با Restricted PostgreSQL Role و DB Fresh-Migrated بالا آمد؛ SMS Fixture OTP را دریافت کرد؛ مرورگر به Registration رسید و Attestation واقعی ارسال کرد | Completion ثبت Passkey؛ ثبت Full Session؛ Sign-in بعد از Registration؛ J5 Acceptance |
| `POST /console/enrol/passkey/finish` | **HTTP `401`** در Real Browser | درخواست Finish توسط App رد شد | علت رد‌شدن، یا اشتباه‌بودن Verifier، یا Timestamp Precision |
| Isolated Bridge + axe | **7 passed**, Exit 0 | Browser API `create/get` و Real Verifier در Harness محلی سازگارند؛ ابزار axe محلی کار می‌کند | صحت Session/Auth State در مسیر Console + PostgreSQL |
| Targeted Locked App/Fake/Fixture Builds | PASS | Executableهای لازم برای Test Harness قابل Build بوده‌اند | سلامت تمام Workspace Targets |
| Feature-enabled Workspace CI | **Exit 101، 0 Workspace Tests run** | Compile پنج Restore Targets شکست خورد | Pass بودن Workspace CI |
| PostgreSQL Integration Profile | **Exit 101، 0 tests** در آخرین اجرا | Compiling blocked by missing Restore interfaces | Pass بودن Integration Profile |
| Full-feature Clippy | FAIL at compilation of Restore targets | آن Targets هنوز Build نمی‌شوند | Clippy پاکِ تمام Workspace |
| Python Repository Suite | **۱۳ Failure از مجموع ۲۵ Test** | Python Checks در وضعیت فعلی سالم نیستند | علت این ۱۳ Failure مشخص نیست؛ نباید حدس زد |
| `cargo fmt --check` | PASS | Format | Correctness/E2E |
| `cargo deny check` | PASS | Known cargo-deny advisories/bans/licenses/sources در Checkpoint فعلی | Production Security کلی |
| Architecture / Release-feature / `git diff --check` | PASS | این Gateهای محدود طبق گزارش سبز بودند | WORM/Test X/Restore Reopen |

**جزئیات Real Browser Failure:**

- Synthetic local HTTPS origin؛
- Chromium از `e2e/fixtures.ts`/Setup واقعی؛
- Loopback-only Linux Network Namespace با **Outbound IPv4/IPv6 Denial**؛
- Providerهای بیرونی و SMS حقیقی استفاده نشد؛
- `real` Mode با restricted DB role و Worker واقعی در Fixture؛
- HTTP OTP verification موفق، Redirect به Registration؛
- Browser `navigator.credentials.create()` و Attestation واقعی را از `passkey.js` تحویل داد؛
- `/console/enrol/passkey/finish` پاسخ `401` داد، در حالی که Fixture انتظار `303` داشت؛
- به علت شکست Finish، Real Passkey Sign-in هنوز امتحان نشد؛
- Cleanup شامل Temporary DB، Relayها و Result Directory پس از Failure اجرا شد؛
- هیچ Session/Cookie به‌صورت جعلی در Browser تزریق نشد؛
- هیچ Security Verifier/CI Filter/Production Gate برای Test تغییر نکرد.

**Fake Browser Limitation:**

- Fake Project OTP + TOTP تا Protected Audit پاس شده؛
- Fake Authenticator هنوز **Opaque Passkey Options** و Synthetic Fixture Response دارد؛
- بنابراین Fake Browser **Passkey واقعی را ثابت نمی‌کند**؛ T474 برای آن قسمت همچنان باز است.

### 6.3. فایل‌های اخیر مربوط به T474 E2E

طبق گزارش ایجنت:

```text
e2e/playwright.config.ts
e2e/fixtures.ts
e2e/backend.ts
e2e/run-backend.py
e2e/backend-smoke.spec.ts

crates/web/static/passkey.js
crates/web/tests/passkey_browser_pages.rs
crates/infra-auth/examples/browser_contract.rs
e2e/setup/bridge-browser.spec.ts
e2e/setup/axe-local.spec.ts

specs/001-admin-foundation/evidence/t474-webauthn.md
```

در جلسهٔ جدید تمام این فایل‌ها باید **از خود Repository** بررسی شوند؛ Handoff تضمین نمی‌کند آخرین Tree دقیقاً همین باشد.

### 6.4. فرضیهٔ اصلی HTTP 401: ناسازگاری دقت زمان

**HYPOTHESIS — هنوز تأیید نشده:**

- Rust `chrono::DateTime` می‌تواند Timestamp با دقت Nanosecond تولید/ذخیره کند؛
- PostgreSQL `timestamp`/`timestamptz` عملاً Microsecond Precision دارد؛
- اگر بخشی از Ceremony یا Authenticated Encryption AAD با `timestamp_ns` Seal شده باشد ولی آن Timestamp پس از Write/Read از PostgreSQL به `timestamp_us` تبدیل شود، بازکردن State یا مقایسهٔ Binding ممکن است Fail شود؛
- این ممکن است به HTTP 401 منجر شود، اما دلایل دیگر مثل Purpose/Browser/Epoch/Session/Challenge/Origin/Revocation/Transaction Timing هم محتمل‌اند.

**تا این لحظه:** فقط Source Lead ایجنت است؛ **هیچ Test واقعیِ `Seal→Commit→Read→Reopen` در گزارش آخر اجرا/Pass/Fail نشده**. هیچ Root Cause قطعی نباید نقل شود.

### 6.5. آخرین مجوز Owner صادرشده در همین گفتگو

آخرین پاسخ Assistant به گزارش فوق، این دستور بود: **`OWNER AUTHORIZATION — T474 REAL WEBAUTHN CEREMONY PERSISTENCE DIAGNOSTIC`**.

Scope مجاز:

1. Trace دقیق از Begin Enrollment، State Creation، Seal، PostgreSQL Write/Commit/Read، Reopen، Finish Service، Verifier و Handler.
2. قبل از Production Code Change یک Focused Real Adapter Test:
   - **A — In-memory Control:** Valid State Seal/Reopen بدون PostgreSQL؛
   - **B — PostgreSQL Round Trip:** Seal → Actual Repo Persist → Commit → Read از Connection مستقل → Reopen با همان Real Verifier؛
   - **C — Precision Differential:** Timestamp با Nanosecond غیرصفر، مقایسهٔ مقدار Original / Protected / SQLx Written / DB Read / Verifier و Control با Exact Microsecond.
3. اگر B پاس شد، عیب را در مراحل واقعی HTTP Finish جست‌وجو کن: Proof Purpose، Target، Browser، Session، Stage، Epoch، Expiry، Origin، RP ID، Challenge Consumption، Revision، Transaction Ordering.
4. اگر **واقعاً دقت زمان علت شد**، Normalize مقدار Timestamp **قبل از Seal و Persist** در همان محل مرجع؛ دو Representation باید برابر باشند؛ No Widening Security Tolerance؛ No Remove Timestamps/AAD؛ No Expiry Extension؛ No Replay/Origin Relaxation؛ ناهمخوانی قدیمی را می‌توان Fail Closed و Fresh Ceremony Request کرد.
5. بعد از GREEN، Real Browser Fixture مجدداً اجرا شود؛ صرف `303` کافی نیست: باید Credential واقعاً Persist شود و Sign-in بعدی با Browser واقعی کار کند.
6. بعد Fake Passkey Adapter اصلاح شود؛ Fake/Real را مستقل Report کن.
7. Restore Compile Failure و Python Failures مستقلاً گزارش شوند؛ T474 تا پاس همهٔ Gateهای لازم Unchecked بماند؛ Production Restore Gate Closed.

**دستور شروع اولویت‌دار برای ایجنت اکنون:**

```text
START WITH THE REAL CEREMONY POSTGRESQL ROUND-TRIP TEST.
Do not edit the verifier or security policy until the
root cause of /console/enrol/passkey/finish HTTP 401 is
verified by a genuine focused RED/GREEN investigation.
```

---

## 7. پنج Test Target که Workspace CI را در Compile می‌شکنند

این یک Blocker **کاملاً مستقل** از Real Browser HTTP 401 است.

### 7.1. سه Target Restore Authorization

Mock/Fake/PostgreSQL Tests برای `RestoreAuthorizeEnrollment` به سرویسی اشاره می‌کنند که در Application هنوز وجود ندارد:

```text
admin::application::restore_authorize_enrollment
```

**وضعیت:** Compile RED با `E0432`/unresolved import، Zero Tests Executed. اثبات Runtime Denial نیست.

### 7.2. دو Target Maintenance Enrollment

Fake Passkey و Fake TOTP `finish_maintenance` را می‌خواهند و چند Type/State که هنوز Implement نشده:

```text
domain::restore_grant
FakeState::restore_enrollment_grants
finish_maintenance (passkey finisher)
finish_maintenance (TOTP finisher)
```

**وضعیت:** Compile RED/Zero Executed، نه Zero-Session runtime proof.

### 7.3. کارهایی که برای سبزشدن CI ممنوع‌اند

- حذف یا انتقال مخفی Test Targets؛
- `#[ignore]`, Skip, Feature Gate ناپیدا، CI/Nextest Filter برای پنهان‌سازی؛
- ساختن No-op/Stub `RestoreGrant` یا `finish_maintenance` که فقط Compile را سبز کند؛
- Fake Approval Validation، Bypass WORM/Origin/Epoch/Session، Session Suppression ظاهری؛
- اعلام «Workspace CI PASS» وقتی اصلاً Test Execution انجام نشده.

### 7.4. تصمیم محدودِ اجازه‌داده‌شده برای ادامهٔ E2E

برای توسعهٔ Fixtureها **Build Targeted Executable** بدون Build همهٔ Tests مجاز شد، اما فقط به‌عنوان **Focused Development Setup Evidence**. این Build **هیچ‌وقت جای Workspace CI را نمی‌گیرد**.

اگر در نهایت T474 Browser Fixture کامل شد اما پنج Restore Targets همچنان Compile نشدند:

- **T474 باید باز بماند** مگر Scope/Task/Gate رسمی، Traceable و Owner-approved تغییر کرده باشد؛
- بهتر است Restore به Workstream جدا با Release Blocker رسمی تبدیل شود؛ ولی تا زمانی که تست‌ها در Workspace هستند، لازم است Build هم درست باشد؛
- Owner باید دربارهٔ راه‌حل واقعی Code/Spec/Test Inventory تصمیم بگیرد؛ **با شل‌کردن Test این مسئله را حل نکن**.

### 7.5. خطای مستقل Python

در آخرین گزارش، Python Suite **۱۳ Failure از ۲۵ Test** داشته است. علت دقیق از گزارش خلاصه معلوم نیست. در Session جدید، قبل از هر داوری:

- دستور دقیق اجرا و خروجی تک‌تک Failureها را از `t474-webauthn.md` یا Transcript جدید بخوان؛
- مشخص کن Error مربوط به Updated Fixture/Script، Command Preconditions، Environment یا Regression واقعی است؛
- نبود Tool/Fixture را با Behavioral RED اشتباه نگیر؛
- پس از اصلاح، همان ۲۵ تست را مجدداً اجرا و واقعی گزارش کن.

---

## 8. Production Restore: چه چیزی واقعاً ثابت شده و چه چیزی ثابت نشده؟

### 8.1. وضعیت اجمالی

| مورد | وضعیت صادقانه |
|---|---|
| External Gate در Startup جدید Worker | **Focused Test PASS** |
| External Gate در Startup Production Listener | **Focused Test PASS** |
| Pending OTP بعد از Restart عادی | **Focused PostgreSQL Test PASS** |
| Two-Worker Duplicate Observation Window | **One observed submission / short window only** |
| Real Worker Durable HTTP-to-SMS | **Focused Test PASS** |
| Attempt Retention Boundary Fake+PostgreSQL | **Focused Tests PASS** |
| Registry Separate Cluster Survives App Restore | **Inert marker storage test PASS** |
| Registry itself rolls back safely | **FAILS as a trust assumption: marker can disappear** |
| WORM Journal Reservation Contract | **NOT VERIFIED; no resource** |
| Test X (Approval spent, Registry rollback, fresh process refuses) | **BLOCKED; never run** |
| First Admin Restore grant implementation | **MISSING; compile RED** |
| Maintenance Finish with zero full sessions | **MISSING; compile RED** |
| Restored old cookie/Passkey/TOTP denial | **UNVERIFIED** |
| Live Worker Fencing (already running workers) | **UNVERIFIED** |
| Full Restore Reconciliation | **UNVERIFIED** |
| Independent Operator Authorization in live infrastructure | **UNVERIFIED** |
| Safe Production Reopening | **NOT AUTHORIZED; gate CLOSED** |
| T485/T486 automated restore release-blocker enforcement | **NOT BUILT at last report** |

### 8.2. چه اطلاعاتی برای Test X نیاز است؟

یک Security Owner باید در آینده فراهم کند:

- Independent WORM namespace برای Synthetic Test؛
- تأیید immutable/append-only + conditional-first-create guarantees؛
- کنترل Versioning/Object Lock COMPLIANCE و Retention و Delete/Overwrite/Delete Marker؛
- Coordinator/Verifier Role references، روش امن احراز هویت؛
- اطلاعات **غیرمحرمانه**: Account Reference, Bucket, Region, Role IDs؛
- Credentials / Private Keys **هرگز در چت قرار نگیرند**؛ باید از Operator Configuration/Secret Store امن وارد شوند.

**بدون این منبع:** Test X Unexecuted باقی می‌ماند. نباید Local File، Developer MinIO یا ordinary PostgreSQL را جایگزین آن کرد.

### 8.3. نکتهٔ بسیار مهم: اعداد پایبندی Restore با «تست Ready» فرق دارند

- باز کردن Gate صرفاً برای اجرای Test مجاز نیست.
- هیچ دستوری برای استفاده از Current Admin Session پس از Restore معتبر نیست مگر Fresh Reconciliation.
- Fail Closed در Unknown Cross-DB Commit/Journal Outcome.
- Old Restored Factors و Sessions هرگز صرفاً با `security_epoch` بازیابی‌شده مورد اعتماد قرار نگیرند.
- `BootstrapAdmin` و `RecoverAdmin` را برای حل بن‌بست دور نزن.
- S3/Journal Trust Boundary به‌صورت نظری مصوب شد، نه Provisioned یا Deployed.

---

## 9. سیاست‌های امنیتی مورد توافق که نباید تضعیف شوند

### 9.1. Proof و Authentication

- Phone/SMS OTP Primary Proof **Full Session نیست**؛
- Full Session فقط طبق قرارداد، پس از عامل دوم معتبر؛
- `SignIn` و `Enrollment` Purposeها Exact Match و Non-interchangeable؛
- Invitation/Recovery صرفاً وقتی Protected Current Authorization وجود دارد؛
- Browser/Session/Target/Stage/Epoch/Expiry binding؛
- CSRF، Trusted Origin، SameSite/Secure Cookies، No-Store؛
- OTP Single-use، Attempt Budget، Phone/IP Rate Limits، Replay Denial؛
- خودِ Client/Form/URL/Query Parameter هیچ‌وقت Authority نیست؛
- WebAuthn `create()` برای Registration و `get()` برای Authentication؛ Challenge/RP ID/Origin/Signature/UV/Counter Policy واقعی؛
- TOTP provisioning secret دقیقاً یک بار، authenticated، response `Cache-Control: no-store`، بدون Redisplay در Refresh/Retry/Concurrent؛
- Restore-only Enrollment نباید Session در DB ایجاد کند (فقط حذف Cookie کافی نیست)؛
- Recovery یا Restore به‌هیچ‌وجه Emergency Full Admin Login ایجاد نکند.

### 9.2. SMS Delivery

- Durable Intake before HTTP Acknowledgment؛
- Generic Uncached 303 برای جلوگیری از Enumeration؛ Request Timing هم اهمیت دارد؛
- Worker خارج از Lock/DB Transaction با Provider حرف بزند؛
- Rate Limit/Abuse Intake وجود مستقل از Identity؛
- SMS Provider Failure/Unknown/Retry/Fallback محدود؛
- Provider Accepted ≠ Handset Delivered؛
- Unknown Outcome ≠ قطعاً Failed؛ No uncontrolled resend؛
- Plaintext OTP در Log/DB/Outbox ممنوع؛
- Restart عادی Pending valid work را Preserve کند؛ Restore از Snapshot آن را Invalid کند؛
- Redispatch در حالتی که قبلاً Provider Send نامعلوم شده ممنوع مگر دقیقاً در قرارداد موجود.

### 9.3. Audit و Transaction

- Audit Sensitive Operations با Business State در یک UoW Commit شود؛
- Audit failure باید Operation را Rollback کند؛
- Audit protected append-only و غیرقابل‌تغییر؛
- Fake و Real باید رفتار امنیتی یکسان داشته باشند؛
- Migration و SQLx Metadata باید به‌روز باشند؛
- Reentrant/Concurrent Worker Cleanup و Replay مقاومت داشته باشند؛
- Test Fixture Secret هیچ‌وقت در Console Output یا CI Log افشا نشود.

### 9.4. Test و Evidence

- Setup Failure ≠ Behavioral RED؛
- Missing Symbol Compile RED می‌تواند برای Task مربوط به Interface معتبر باشد، اما Zero Executed یعنی **هیچ Behavioral Rejection ثابت نشده**؛
- Green Unit/Harness ≠ Green End-to-End HTTP؛
- 303 Response به تنهایی ≠ Credential Registered یا Authorized Session؛
- Production Deployed Evidence ≠ Simulation/Fixture Passed؛
- Full Suite با 0 Executed ≠ Passing Suite؛
- Security Advisory را با Ignore/Blanket Waiver پنهان نکن؛
- Evidence دقیق شامل Command، Exit Status، Count، Filter/Skipped، Failed Reason، Fixture/Environment، Timestamp و Changed Files.

## 10. Roadmap دقیق Phase 9 بعد از T474

این جدول بر مبنای محتوای تاریخی `tasks.md` بازیابی‌شده است. **Hermes باید آن را با `./specs/001-admin-foundation/tasks.md` در Working Tree تطبیق دهد؛ ترتیب و متن نسخهٔ واقعی همان فایل مرجع است.**

| ID | نوع/هدف | فایل‌ها و معیارهای مهم |
|---|---|---|
| `T474` | **Setup** dual-backend Playwright | `e2e/fixtures.ts`, `e2e/playwright.config.ts`، Loopback, outbound deny, virtual authenticator, teardown |
| `T475` | **Acceptance:** `J5_foundation_safe_change_and_recovery` | `e2e/admin-foundation.spec.ts`؛ Fake + Real؛ OTP/Passkey/TOTP، Settings، Review، Publish، Audit، Rollback، Recovery، Old Cookie Denial، Unknown Impact، Six OFF Flags |
| `T476` | **Write failing test:** `browser_dialog_returns_focus_without_traps` | `e2e/browser_focus.spec.ts`؛ Focus Trap/Return در Strict CSP |
| `T477` | **Make pass:** Dialog Keyboard/Focus | `crates/web/templates/partials/dialog.html`, `crates/web/static/dialog.js` و Hook موردنیاز |
| `T478` | **Write failing test:** `rendered_console_text_and_focus_meet_unrounded_contrast` | `e2e/browser_contrast.spec.ts`؛ Rendered contrast 4.5:1 body text؛ 3:1 large text، controls/focus |
| `T479` | **Make pass:** Contrast token-role mapping | `crates/web/static/console.css`، بدون Color Literal جدید یا کاهش Threshold |
| `T480` | **Write failing test:** `console_reflows_without_clipping_at_supported_viewports` | `e2e/browser_reflow.spec.ts`؛ 360/768/1024/1440، Zoom/Reflow |
| `T481` | **Make pass:** Responsive Reflow | `crates/web/static/console.css`، Token/Logical Properties، بدون پنهان‌شدن Actionable Content |
| `T482` | **Acceptance:** `console_locale_theme_keyboard_and_axe_matrix` | `e2e/accessibility.spec.ts`؛ FA/EN × Light/Dark/System × 360/768/1024/1440 × Backendها؛ No-JS TOTP؛ No-htmx؛ Keyboard؛ Reduced Motion؛ axe؛ strict CSP؛ Swagger initialization |
| `T483` | **Write failing test:** `quality_gates_enforce_decided_coverage_without_invented_thresholds` | `scripts/tests/test_quality_gates.py`؛ ≥90% Coverage برای کرِیت‌های موجودِ مربوط؛ عدم جعل Coverage آینده |
| `T484` | **Make pass:** Quality Gates | `scripts/check-quality-gates.py`, `.github/workflows/ci.yml`, `nightly.yml` |
| `T485` | **Write failing test:** `full_product_release_blocks_missing_GR1_to_GR9_and_J1_to_J5` | `scripts/tests/test_release_readiness.py`؛ Missing GR/J/legal/accounting/assets/name باید Full Release را Block کنند؛ Restore Risk باید طبق Owner-approved scope Trace شود |
| `T486` | **Make pass:** Release Readiness | `scripts/check-release-readiness.py`, `.github/workflows/release-readiness.yml`؛ Foundation Acceptance ≠ Full Product Release |
| `T487` | **Write failing test:** `operator_docs_cover_real_fake_seed_security_and_device_acceptance` | `scripts/tests/test_development_docs.py`؛ Device/assistive evidence، Fake/Real Commands، Ten Defaults/Six OFF |
| `T488` | **Make pass:** Operator Documentation | `docs/development.md`, `quickstart.md`, `checklists/acceptance.md` |
| `T489` | **Write failing test:** `deployment_uses_release_binary_and_restricted_runtime_identity` | `scripts/tests/test_deployment.py`؛ Release Image، Restricted User، Separate migration/worker/serve، No Fake Keys |
| `T490` | **Make pass:** Production Docker/Compose | `deploy/Dockerfile`, `deploy/compose.yml`، No Fake Fallback/No Vendor Calls in Image Tests |
| `T491` | **Final Verify Checkpoint** | Dual Backend E2E + axe + Rust/Python/SQLx/Swagger/Architecture/Coverage + `check-test-traceability.py --mode final`؛ ۱۶ Port و دو SMS Adapters و هر دو Feature Graph؛ هنوز Full Product Release ممکن است Block باشد |

### 10.1. Accessibility Notes

- WCAG 2.2 AA، FA/EN، RTL/LTR، Bidi/Digits، Themeهای Light/Dark/System؛
- No-JS TOTP و No-htmx Management باید واقعی باشند؛
- T482 باید `swagger_initializes_under_strict_csp_without_external_requests` را در هر دو Backend اجرا کند؛
- Listener برای Security Policy Violation و Request Attempt Capture باید **قبل از Page Navigation** نصب شود؛
- فقط اینکه `api/docs` HTML رندر شد کافی نیست: Swagger باید initialize و OpenAPI schema از همان Origin دریافت و Health operation رندر شود؛
- Strict CSP نباید برای Pass شدن Test شل شود؛
- فونت/Design Token پروژه و Vazirmatn طبق قرارداد حفظ شود.

### 10.2. Quality/Release Notes

- `check-test-traceability.py --mode partial` با `--mode final` فرق دارد؛ Partial فقط Planned Drivers و Completed Boundary را می‌سنجد؛ Final نیاز به **Actual Trait/Fake/Real/Shared Contract/Mock Interactions** برای همهٔ ۱۶ Port دارد؛
- Full Product Release باید برای امکانات Undelivered و Guardrailهای `GR1–GR9` و Journeyهای `J1–J5` Fail Closed بماند؛
- T485/T486 هنوز در آخرین گزارش **اجرا/Implement نشده‌اند**؛ بنابراین صرف اشاره به «Release Blocker» در Evidence به معنی Enforced CI Gate نیست؛
- هیچ «Green Skipped» یا «Zero Executed = Pass» مجاز نیست؛
- مالک Git Commit است؛ Agent اجازهٔ Commit/Push/Reset/Rebase/History Rewrite ندارد مگر بعداً صریحاً مجاز شود.

---

## 11. Inventory مسیرهای Repository که Hermes باید مستقیم باز کند

**توجه:** این یک فهرست ترکیبی از فایل‌های گزارش‌شده در گفت‌وگوست، نه تأیید Snapshot فایل‌سیستم. تمام مسیرهای زیر نسبت به `git rev-parse --show-toplevel` هستند. بعضی فایل‌ها ممکن است در Working Tree هنوز ایجاد نشده باشند. فایل‌های ناموجود Restore به‌ویژه به معنی Implementation انجام‌شده نیست.

### 11.1. حاکمیت و مشخصات

```text
AGENTS.md
.specify/memory/constitution.md
docs/README.md
docs/tankhor-prd.md
docs/tankhor-technical-spec.md
docs/tankhor-rust-implementation-pack.md
specs/001-admin-foundation/tasks.md
specs/001-admin-foundation/spec.md
specs/001-admin-foundation/plan.md
specs/001-admin-foundation/data-model.md
specs/001-admin-foundation/research.md
specs/001-admin-foundation/quickstart.md
specs/001-admin-foundation/contracts/*
specs/001-admin-foundation/evidence/t474-webauthn.md
specs/001-admin-foundation/checklists/acceptance.md  # ممکن است هنوز وجود نداشته باشد
```

### 11.2. Real WebAuthn، Authentication Services و HTTP

```text
crates/admin/src/application/request_admin_otp.rs
crates/admin/src/application/verify_admin_otp.rs
crates/admin/src/application/get_enrollment.rs
crates/admin/src/application/enrollment.rs
crates/admin/src/application/console_access.rs
crates/admin/src/application/bootstrap_admin.rs
crates/admin/src/application/recover_admin.rs
crates/admin/src/application/mod.rs
crates/admin/src/ports/*
crates/admin/src/domain/*

crates/infra-auth/src/*
crates/infra-auth/examples/browser_contract.rs
crates/infra-postgres/src/*
crates/infra-postgres/migrations/0011_otp_attempt_retention.sql
crates/infra-postgres/tests/integration_otp_challenge_repository.rs

crates/web/src/console/auth.rs
crates/web/src/console/enrollment.rs
crates/web/src/console/mod.rs
crates/web/static/passkey.js
crates/web/templates/console/enrollment.html
crates/web/templates/console/second_factor.html
crates/web/tests/passkey_browser_pages.rs
crates/web/tests/auth_continuation.rs
```

### 11.3. Fake/Real Composition، Worker، Restore Test Targets

```text
crates/testkit/src/fakes/admin_authenticator.rs
crates/testkit/src/fakes/*
crates/testkit/tests/mock_restore_authorize_enrollment.rs   # نام دقیق از Repo بررسی شود
crates/testkit/tests/fake_restore_authorize_enrollment.rs   # نام دقیق از Repo بررسی شود
crates/testkit/tests/fake_finish_passkey_enrollment.rs
crates/testkit/tests/fake_finish_totp_enrollment.rs
crates/testkit/tests/fake_request_admin_otp.rs
crates/testkit/tests/mock_request_admin_otp.rs

crates/app/src/composition.rs
crates/app/src/serve.rs
crates/app/src/main.rs
crates/app/tests/*
crates/app/tests/support/registry_storage_boundary.py
crates/worker/src/*

# Missing interfaces per last compiler report:
admin::application::restore_authorize_enrollment
domain::restore_grant
FakeState::restore_enrollment_grants
finish_maintenance (both factor finishers)
```

**تأکید:** دو نام `mock_restore_authorize_enrollment.rs` و `fake_restore_authorize_enrollment.rs` در این فهرست **نام‌های احتمالی برای پیدا کردن تست‌ها** هستند، نه نام قطعی گزارش‌شده؛ از Actual Repository/`rg` تأیید شود. کاربر قبلاً تأکید کرده فایل‌هایی که وجود ندارند، نباید وجودشان فرض شود.

### 11.4. Browser Tests و Build/Deployment

```text
e2e/package.json
e2e/package-lock.json
e2e/playwright.config.ts
e2e/fixtures.ts
e2e/backend.ts
e2e/run-backend.py
e2e/backend-smoke.spec.ts
e2e/setup/axe-local.spec.ts
e2e/setup/bridge-browser.spec.ts

.justfile or justfile                # نام دقیق را بررسی کن
.github/workflows/ci.yml
.github/workflows/nightly.yml
.github/workflows/release-readiness.yml   # T486؛ هنوز ساخته نشده طبق گزارش
scripts/check-architecture.py
scripts/check-test-traceability.py
scripts/check-release-readiness.py       # T486؛ هنوز ساخته نشده طبق گزارش
scripts/tests/*
.cargo/config.toml
.config/nextest.toml
Cargo.toml
Cargo.lock
.sqlx/query-*.json
rust-toolchain.toml
deny.toml
```

---

## 12. فرمان‌ها و شیوهٔ بررسی برای Hermes در ریشهٔ Repository

این‌ها **نمونه‌های مرجع/گزارش‌شده** هستند. قبل از اجرا، Root Workspace، Target/Featureها، `justfile` و اسکریپت‌های موجود را بخوان؛ صرفاً از روی این Handoff دستور ناشناختهٔ Environment نساز.

### 12.1. وضعیت Git و Task IDs

```bash
git status --short
git diff --check
git diff --stat
rg -n 'T47[0-9]|T48[0-9]|T491' specs/001-admin-foundation/tasks.md
```

Agent نباید Git Reset/Rebase/Clean/Commit انجام دهد. تغییرات Legitimate قبلی باید حفظ شوند.

### 12.2. E2E Runnerهایی که ایجنت واقعاً گزارش کرده

```bash
python3 e2e/run-backend.py fake
python3 e2e/run-backend.py real
```

نتایج آخرین بار: Fake 1 Pass، Real 1 Fail (Passkey Finish 401). این دستورات ممکن است وابستگی به Namespace/Permission/Fixture مخصوص داشته باشند؛ اسکریپت را قبل از اجرا بخوان.

### 12.3. Browser Setup، Locked NPM، axe

```bash
cd e2e
export PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers
npm ci --offline --ignore-scripts --no-audit --no-fund
npx --no-install playwright install chromium --only-shell
npx --no-install playwright test --list
npx --no-install playwright test setup/axe-local.spec.ts
npx --no-install playwright test setup/bridge-browser.spec.ts
```

**هشدار:** نصب Browser ممکن است Network Allowance یا Cache متفاوت بخواهد؛ نباید از Browser سیستم به عنوان جایگزین بدون مجوز استفاده کرد. اگر Browser Missing است، **Tool Setup Blocker** است.

### 12.4. Rust و Quality Gates

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo deny check
# Workspace/CI full command must be read from .github/workflows/ci.yml and justfile.
# Examples to reconcile with repository requirements:
cargo nextest run
cargo nextest run --profile integration
SQLX_OFFLINE=true cargo check --locked --workspace --all-targets --all-features
python3 scripts/check-architecture.py
python3 scripts/check-test-traceability.py --mode partial
```

**مهم:** `cargo nextest` ممکن است در این Workspace توسط Test Runner خاص Fixture/Nextest Profile پیکربندی شده باشد. خطای `exit 105, 0 executed` برای Setup در Checkpoint سابق با خطای `exit 101` برای Compile در Checkpoint جدید یکسان نیست. Exit Status را دقیق گزارش کن.

### 12.5. جلوگیری از Disk Exhaustion

در گفت‌وگوهای قبلی برای Buildهای بزرگ Rust از این Environment استفاده شده بود:

```bash
export CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0
```

صرفاً به عنوان دستور عملی و بعد از بررسی سازگاری با CI/Fixture. این Environment نباید برای عوض‌کردن Semantics یا پنهان‌کردن Failures استفاده شود.

### 12.6. Commandهای SQLx

```bash
# Read authoritative justfile and CI workflow first.
# Formerly reported:
cargo sqlx prepare --check --workspace -- --all-targets --all-features
```

`SQLX_OFFLINE=false` برای Preparation آنلاین با PostgreSQL دارای Migrationهای واقعی، بعد `SQLX_OFFLINE=true` برای Locked Offline Validation. بعد از تغییر Migration باید فایل‌های `.sqlx` Refresh شوند؛ دستور دقیق Fixture Owner/Role را از `integration-fixtures.md` و `justfile` بخوان.

---

## 13. چگونه گزارش جدید ایجنت را تحلیل کنیم؟

### 13.1. دسته‌بندی سه‌گانهٔ دائمی

از این پس برای پرهیز از پیچیده‌شدن T474، هر STOP/Report را به سه Bucket تقسیم کن:

**A. Browser E2E / Application Authentication**

- آیا Fake Project واقعاً OTP→Passkey/TOTP→Full Session را با Browser انجام می‌دهد؟
- آیا Real Project Registration Finish و Sign-in را با HTTP واقعی کامل می‌کند؟
- آیا Passkey Ceremony State با PostgreSQL Roundtrip سالم می‌ماند؟

**B. Workspace Build Health / Test Inventory**

- پنج Restore Test Target باید Compile شوند و هیچ Test پنهان نشود؛
- Python ۱۳ Failure باید علت‌یابی شوند؛
- SQLx/Clippy/Deny/Architecture باید پس از آخرین Diff سبز باشند؛
- Integration Profile واقعاً Test اجرا کند.

**C. Production Disaster Recovery / Release Readiness**

- Production Gate Closed؛
- WORM خارجی و Test X Unavailable؛
- First-Admin Restore Grant/Session Isolation/Live Fencing/Reconciliation Unverified؛
- Full-Product Release Blocker باید eventually در T485/T486 enforce شود، نه فقط Documentation.

### 13.2. چارچوب تصمیم دادن

هر بار به ترتیب:

1. **ادعا:** ایجنت دقیقاً چه نتیجه‌ای می‌گوید؟
2. **مدرک:** Test Name، Command، Code Path، Result، Exit، Runtime vs Compile/Setup؟
3. **Scope:** آیا در Task جاری یا مجوز قبلی جا دارد؟
4. **علت واقعی:** اثبات شده یا حدس؟
5. **Security Model:** آیا طرح پیشنهادی Boundaries را حفظ می‌کند؟
6. **کوچک‌ترین اصلاح:** فقط یک Focused Layer، اول Genuine RED، سپس GREEN؛
7. **Next Step:** دستور انگلیسی با `AUTHORIZED`, `PROHIBITED`, `TESTS`, `STOP CONDITIONS`, `REPORT`؛
8. **Completion:** T474/T475 فقط با Evidence همان سطح، نه با مقایسهٔ مبهم با Passهای سابق.

### 13.3. خطاهای رایج در این گفتگو که نباید تکرار شود

- `Compile RED` به معنای «Runtime Denial ثابت شد» نیست؛
- Unit `WebAuthn` موفق، HTTP Finish 401 را توجیه نمی‌کند؛
- `303` پاسخ OTP به‌تنهایی یعنی delivery/eligibility/authority موفق شده؟ **خیر**؛
- `1 passed, 5 filtered` یعنی همهٔ Fake Functionality قبول است؟ **خیر**؛
- یک Snapshot تست با 3-second duplicate observation یعنی Exactly-once SMS؟ **خیر**؛
- یک Database دیگر در همان Cluster برای Independent Registry کافی است؟ **خیر**؛
- Independent PostgreSQL Registry Silent Rollback خودش را تشخیص می‌دهد؟ **خیر**؛
- Ed25519 Signature ثابت می‌کند Approval استفاده نشده؟ **خیر**؛
- WORM Journal صرفاً در سند طراحی کافی است؟ **خیر**؛
- Suppress Cookie باعث می‌شود `finish_maintenance` Full Session ندهد؟ **خیر**؛
- T485/T486 هنوز ساخته نشده ولی می‌توان گفت Release Gate به صورت CI Enforced است؟ **خیر**؛
- Python Tests در Checkpoint قدیمی پاس بوده، پس ۱۳ Failure فعلی نادیده گرفته شود؟ **خیر**.

---

## 14. اولویت‌بندی اجرایی پیشنهادی برای ادامهٔ واقعی

این بخش **پیشنهاد مدیریت پروژه** بر اساس آخرین Snapshot است، نه تغییر در `tasks.md`.

### اولویت ۱ — Diagnose `401` در Real Passkey Finish

**ابتدا هیچ Production Code تغییر نده.** از Agent بخواه:

1. `t474-webauthn.md`، `passkey.js`، `RealAdminAuthenticator`، Application Enrollment و PostgreSQL Ceremony Repo را بخواند؛
2. محل دقیق تولید `401` را با Safe Internal Classification پیدا کند (بدون Leaking Sensitive Error به HTTP)؛
3. Focused In-memory vs PostgreSQL Roundtrip Test بنویسد و اجرا کند؛
4. Nanosecond vs Microsecond Differential را با Controlled Timestamp ثابت یا رد کند؛
5. فقط در صورت Root Cause قطعی، Minimum Fix را در منبع Canonicalization اجرا کند؛
6. Negative Tests حفظ Signature/Origin/Challenge/Purpose/Epoch/Expiry/Replay را اجرا کند؛
7. `python3 e2e/run-backend.py real` را بازاجرا کند؛
8. اگر Registration 303 گرفت، Credential Persistence و Passkey Sign-in را نیز از HTTP واقعی ثابت کند.

**توصیهٔ فنی:** اگر PostgreSQL Timestamps از Original Precision کم می‌کنند، باید Representation ثابت **قبل از Seal** باشد. اما هیچ‌چیز را بی‌دلیل به Timestamp منتسب نکن؛ ممکن است Session/Proof/Stage/Epoch یا نام Route (`/console/enrol/passkey/finish`) مشکل واقعی باشد.

### اولویت ۲ — Fake Browser WebAuthn

بعد از Root Cause Real:

- Fake Adapter قبلی Opaque/Synthetic را به Standard Options + Browser-generated Signed Assertion هماهنگ کن؛
- فقط با Test-first و Verify واقعی Signature/Challenge/Origin/RP ID؛
- Shared Contractها را پاس کن؛
- Fake Playwright Project را با Passkey هم تست کن؛ TOTP Pass موجود را حفظ کن.

### اولویت ۳ — Workspace CI و Restore Tests

- برای پنج Target، Missing Interfaceهای واقعی با Traceable Scope حل شود یا Owner رسمی دربارهٔ Spec/Test Inventory تصمیم بگیرد؛
- هیچ Dummy Symbol/Ignore/Skip؛
- اگر WORM خارجی هنوز موجود نیست، Runtime Test X باید صادقانه Blocked بماند؛
- راه‌حل معماری برای Compile Health، نباید Security Acceptance را جعل کند؛
- Python Suite ۱۳ Failure را مستقل Diagnose کن؛
- Full Integration Profile را با Setup معتبر اجرا کن؛
- وضعیت نهایی T474 بدون Workspace CI Pass نباید Complete گزارش شود، مگر تغییر رسمی و صریح در معیار Completion.

### اولویت ۴ — T475 بعد از T474

وقتی و تنها وقتی T474 با معیارهای فعلی کامل شد، از Agent بخواه `J5_foundation_safe_change_and_recovery` را با دو Project اجرا کند؛ به T476+ زودتر نپرد.

### اولویت ۵ — Production Restore

- Security Owner باید WORM Test Resource واقعی فراهم کند؛
- Test X، Journal/Registry/Grant، Maintenance Session Isolation، Independent Roster Verification، Live-worker Fencing، Post-restore Denial و Reopening را مستقل و واقعی ثابت کند؛
- نبودشان باید مانع Production Release باشد؛
- در طول Feature Development هیچ‌کس حق Open کردن Gate به خاطر «پاس شدن تست‌های دیگر» ندارد.

---

## 15. Chronology خلاصهٔ Checkpointهای عددی؛ چرا اعداد قدیمی نباید Current State فرض شوند؟

این جدول کمک می‌کند AI جدید وقتی گزارش‌های قدیمی متفاوت می‌بیند، آن‌ها را با وضعیت فعلی اشتباه نگیرد. فقط اعداد و نتایجی آمده‌اند که در همین گفت‌وگو یا Context قبلی گزارش شده‌اند؛ **هر ردیف مربوط به همان زمان و همان Git Tree است**.

| مرحله/گزارش | مشاهدهٔ گزارش‌شده | محدودیت |
|---|---|---|
| پایان T469 (گزارش قبلی) | CI 365/365؛ PostgreSQL 71/71؛ Python 25/25؛ fmt/clippy/deny و سایر Gateها | قبل از تغییرات گستردهٔ T474؛ Current CI نیست |
| پایان T470/T471 | Full SQLx prepare/freshness، دو DB کاملاً Migrated، Metadata Generated | قبل از Migrationهای بعدی |
| T472 | Playwright 1.65.1 و Chromium r1255 Browser Smoke موفق | Setup، نه J5 |
| T473 | axe 4.14.0 + local harmless page، 1/1 pass، 0 requests | Setup، نه WCAG App |
| T474 Bridge Fix | Browser Test ابتدا 2 RED، بعد suite 6/6 GREEN | Harness نه Real Console Finish |
| T474 HTTP Enrollment RED | 2 failed، 0 passed، Exit 100، Zero SMS Submission | Intent/Delivery gap؛ Handoff GREEN در آن گزارش نبود |
| T474 Real Worker Restart | Focused 3/3 | Durable submission در Fixture؛ نه Exactly-once |
| T474 حوالی Retention | CI 376/376؛ Integration 76/76؛ Python 25/25 | Snapshot تاریخی پیش از Restore Test Compile REDها |
| T474 بعد از Startup Gate | App 10/10؛ Fake 190/190؛ SQLx 11 migrations | Focused checkpoint، نه تمام Future Restore Cases |
| T474 بعد از `url` Fix | url 2.5.9، `cargo deny check` pass؛ Locked Clippy/check Pass؛ 378/378 feature-enabled CI، 54 binaries excluded | Snapshot قبل از Tests Missing Restore Interfaces؛ excluded را هم Report کرده بود |
| T474 بعد از Test X Resource Inspection | WORM not configured؛ Test X unrun | No Journal evidence |
| T474 بعد از Workspace Restore Driver Additions | `cargo test --no-run` Exit 101، 0 Workspace Executed؛ Full Integration به علت Missing Interfaces Blocked | **Workspace Current Blocker** |
| **آخرین T474 Playwright** | **Fake 1 Pass؛ Real 1 Fail (401)؛ Bridge/axe 7 Pass؛ Python 13 Fail/25؛ CI/Integration Exit 101** | **مبنای شروع Session جدید** |

### 15.1. Security Advisoryهای مهم

- یک Advisory قدیمی در مسیر `webauthn-rs → crypto-glue → rsa` با شناسه `RUSTSEC-2023-0071` در Phase 3 بررسی شد؛ Exception کاملاً scoped با Approval Owner و دلیل Public-Key-Only استفاده در WebAuthn. **این یک استثنای تاریخی مشخص است، نه مجوز Waiverهای جدید**.
- در جریان T474، `url 2.5.8` تحت `RUSTSEC-2026-0592` گزارش شد؛ RustSec نسخهٔ `2.5.9` را نخستین Fixed معرفی کرده بود. Owner ارتقای محدود دقیق را اجازه داد و Agent بعداً گزارش کرد Lockfile از قبل `url 2.5.9` را Resolve می‌کند، `cargo deny check` Pass است، و Tests مربوط به Origin/CSRF/Ingress Pass شده‌اند.
- آخرین Checkpoint `cargo deny check` را PASS گزارش کرد؛ پس **نباید برای `url` دوباره بی‌دلیل Upgrade Broad یا Ignore ایجاد شود**. نسخهٔ Actual Lockfile همچنان بررسی شود.

### 15.2. فرق Release و Feature Completion

- پایان Admin Foundation ≠ آمادگی کل محصول Tankhor؛
- شش Flag همچنان OFF/Not Delivered؛
- Wallet/Media/Generation و بعضی GR/J ممکن است متعلق به Featureهای آینده باشند؛
- T485/T486 باید Release Readiness را واقعی و صادقانه Block کنند؛
- Production Restore نیز بنا بر Owner-Decision بخش مهم Release Blocker است، ولی پیوند رسمی آن به Spec/CI باید هنگام T485/T486 با مرجعیت Governing Documents reconcile شود.

---

## 16. سؤالاتی که Hermes باید با خواندن فایل‌های محلی پاسخ دهد، نه با درخواست Upload

تمام `*.md`، Specها، کد و Evidence در Working Tree پروژه قابل‌بررسی‌اند. **Hermes باید با ابزار File/Terminal خودش مسیرهای واقعی را باز کند**؛ Upload یا Copy/Paste این منابع توسط کاربر لازم نیست. در صورت ناموجودبودن یک فایل، با ابزار جست‌وجوی محلی و گزارش دقیق بررسی کن:

1. آخرین `tasks.md` آیا هنوز T474 اولین Unchecked است؟ شمار ۴۹۱ ID حفظ شده؟
2. در `AGENTS.md` و Constitution v2.0.0، آیا Authorizations قبلی با ترتیب مرجعیت سازگارند؟
3. در `evidence/t474-webauthn.md` دقیقاً کدام Run IDs، Commands، CI/Python Stack Traces ثبت‌اند؟
4. Repository جدید آیا برخلاف آخرین گزارش، SQLx/HTTP/Restore Targetها اصلاح شده‌اند؟
5. `401` از کدام کد/مرحله Return می‌شود؟ Handler, Application, Repository, Verifier, Crypto Unseal؟
6. `chrono` و SQLx دقیقاً کدام Timestamp را در AAD/State/Session ذخیره می‌کنند؟ Precision واقعی Original و DB Read چه اختلافی دارد؟
7. آیا `FinishPasskeyEnrollment` در Real HTTP از همان Ceremony Challenge/Browser/Epoch استفاده می‌کند که Registration Begin ساخت؟
8. آیا Malformed/Invalid Attestation به 401 مپ شده یا مسئلهٔ Proof Authorization است؟
9. مسیر Fake Browser Passkey هنوز opaque است یا Agent آن را بعداً اصلاح کرده؟
10. دقیقاً چه پنج Test Target و چه Import/Methodهای Missing وجود دارند؟ آیا یکی از آن‌ها از محدودهٔ T474 خارج است؟
11. چرا Python Suite 13 Failure دارد؟ Syntax/Fixture/Profile/Traceability/Task Artifact? فقط با Output پاسخ بده.
12. آیا Full PostgreSQL Integration به خاطر Compile Failure Exit 101 است، یا Setup Failure Exit 105 هم مستقل وجود دارد؟
13. چه چیزی Real `cargo deny`/Clippy/Architecture را اکنون Block می‌کند؟
14. آیا T485/T486 Release Readiness Workflow ساخته شده یا هنوز Future Task است؟
15. آیا Production Gate واقعاً Closed است و هیچ Test به اشتباه آن را باز نکرده؟

**اگر پاسخ در فایل‌های پروژه یا Evidence وجود دارد، از کاربر دوباره نپرس.** اگر فایل در Backend واقعی Hermes قابل‌دسترسی نیست، ابتدا `pwd`، `terminal.cwd`، Mount/SSH path و root مخزن را بررسی کن؛ سپس دقیق بگو کدام مسیر/دسترسی ناقص است. هرگز Upload فایل‌های موجود در Repo را درخواست نکن.

---

## 17. پرامپت اصلی Hermes برای شروع Session از داخل Repository

این متن را **به Hermes که داخل Root پروژه اجرا شده** بده. کل Handoff باید از فایل `./TANKHOR_HERMES_HANDOFF.md` خوانده شود و همهٔ اسناد دیگر هم با **مسیر نسبی از همان Root** باز شوند. **هیچ Attachment یا Upload لازم نیست.** هدف آن انتقال دقیق Context و اجازهٔ اجرای **فقط آخرین Diagnostic مجاز** است.

```text
You are Hermes Agent, running inside the Tankhor Rust Git repository.
Act as a hands-on senior Rust engineering lead and security reviewer.
This is a continuation of a long, security-sensitive implementation.

LOCAL CONTEXT ENTRYPOINT:
  ./TANKHOR_HERMES_HANDOFF.md

NEVER ask me to upload repository files. You have filesystem tools.
Find and read the actual files at their repository paths.

PRE-FLIGHT (READ-ONLY):
1. Use your terminal/filesystem tools to confirm pwd, git repository
   root, git status, diff, and which filesystem backend is active.
   If terminal.cwd points elsewhere, resolve the actual checkout;
   do not assume a host path exists in a Docker/SSH backend.
2. Read ./TANKHOR_HERMES_HANDOFF.md in its entirety. If a tool output
   is truncated, continue reading in chunks until the end.
3. Read ./AGENTS.md and ./docs/README.md FIRST, then follow their
   actual authoritative source hierarchy.
4. Read the current files from disk, not chat attachments:

   ./.specify/memory/constitution.md
   ./specs/001-admin-foundation/tasks.md
   ./specs/001-admin-foundation/spec.md
   ./specs/001-admin-foundation/plan.md
   ./specs/001-admin-foundation/data-model.md
   ./specs/001-admin-foundation/research.md
   ./specs/001-admin-foundation/quickstart.md
   ./specs/001-admin-foundation/contracts/*.md
   ./specs/001-admin-foundation/evidence/t474-webauthn.md

   Also read the exact relevant Rust/JS/Python/SQL files identified
   in handoff sections 6, 7, 11 and 12, and relevant CI/justfile
   definitions. Respect any further file instructions you discover.
5. If an expected file is absent, search the local checkout and
   report the exact missing path. Do not invent it or request upload.
6. Reconcile git task checkboxes, unique ID count, changed files,
   source code and executable evidence with the historical handoff.
7. Explain the verified current checkpoint and discrepancies in
   concise Persian, before making production edits.

HISTORICAL SNAPSHOT AS OF 2026-11-23 (NOT AUTOMATICALLY CURRENT):
- 491 unique tasks; T468–T473 complete; T474 first incomplete.
- T475 not started.
- Fake Playwright run 1 PASS, real OTP + TOTP -> protected audit;
  this does NOT prove fake browser WebAuthn.
- Real PostgreSQL Playwright 1 FAIL: OTP succeeded and browser
  submitted passkey attestation, then POST /console/enrol/passkey/finish
  returned HTTP 401 instead of expected 303.
- Isolated WebAuthn bridge/axe setup 7 PASS.
- Five preserved unfinished restore tests block workspace build
  (exit 101 before any workspace/integration tests executed).
- Full-feature Clippy blocked by the same missing symbols.
- Python suite reported 13 failed of 25. Causes not yet proven.
- Production RESTORE gate CLOSED; independent WORM journal absent,
  anti-rollback Test X UNEXECUTED; full restore safety unverified.

CURRENTLY AUTHORIZED TECHNICAL WORK (NARROW SCOPE):
Investigate real WebAuthn ceremony persistence first, using focused
real-adapter tests. Compare real seal/reopen in memory with the
actual PostgreSQL write, commit, independent-connection read and
reopen. Include controlled nanosecond vs microsecond time precision
cases. Trace the exact origin of the HTTP 401 through HTTP handler,
application service, proof/session checks, persistence and verifier.
Timestamp mismatch is only a HYPOTHESIS. Establish a genuine RED
before the smallest warranted production fix; preserve existing
WebAuthn security checks. Rerun focused GREEN and the real browser
flow after correction. If this root cause is not supported, continue
investigating rather than forcing the hypothesis.

You may write narrowly scoped diagnostic tests and the minimal
correction warranted by a proven defect, under the previously
recorded owner authorization and governing project instructions.
Do NOT treat this context handoff as permission to redesign restore.
Before editing production code, report the exact failing test,
actual RED output and the minimal set of intended files.

NEVER:
- Treat setup/compile failure as a behavioral runtime failure.
- Claim zero executed tests as GREEN.
- Modify or weaken the real WebAuthn verifier, CSRF, Origin, RP ID,
  purpose, challenge, replay, epoch, session or audit policy.
- Delete/ignore/disable restore tests to make workspace CI compile.
- Inject sessions/cookies or substitute synthetic browser assertions.
- Claim production restore, Test X or T475 passed.
- Open the production restore gate.
- Change Constitution v2.0.0 or renumber/remove any task ID.
- Git commit, push, rebase, reset, clean, force checkout or rewrite.
- Read or print credentials/secrets into the chat or logs.

Separate results into three independent evidence tracks:
A. WebAuthn/Playwright E2E (fake and real separately).
B. Workspace/CI/Python/integration build health.
C. Production restore/release blockers and WORM prerequisite.

If source documents or contracts genuinely conflict, STOP with
file/line references and ask for the minimum owner decision.
Otherwise continue strictly within the authorized T474 diagnostic,
using real tools and citing exact local paths, commands and exits.

FIRST RESPONSE:
In Persian, provide:
- verified repo root and current task/checkpoint;
- actual state of T474 and git changes;
- the three independent blockers/evidence tracks;
- the exact focused next WebAuthn diagnostic test;
- whether you can proceed under existing authorization.
No fabricated PASS; no request for file uploads.
```

**اگر Hermes در پروژه‌ای متفاوت یا Docker/SSH اجرا می‌شود:** ابتدا باید مخزن را در Filesystem همان Backend Mount/Expose کنی و `terminal.cwd` را روی آن تنظیم کنی. اجرای Hermes در یک Directory Host به‌تنهایی تضمین نمی‌کند که ابزارهای Agent در Container همان Directory را ببینند. اگر Context Entry Point در Root دیگری ذخیره شده، `./TANKHOR_HERMES_HANDOFF.md` را در پیام آغازین با مسیر واقعی آن جایگزین کن.

---

## 18. نمونهٔ قالب مطلوب گزارش از Agent برای ادامه

این بخش یک قالب پیشنهادی است. کاربر می‌تواند هر بار آن را به ایجنت بدهد، ولی Test Name/Scope همیشه باید از Task واقعی گرفته شود.

```markdown
# Tankhor T474 STOP / CHECKPOINT

## 1. Task inventory
- Completed: ...
- First unchecked: T474
- T475 started? No
- Unique task IDs: 491

## 2. Repository state
- Git status summary:
- Exact changed files:
- Unapproved changes: none / details

## 3. Evidence matrix
| Test/command | Backend | Setup/compile/runtime | Exit | Passed | Failed | Skipped/filtered | Actual observation |
|---|---|---|---:|---:|---:|---:|---|

## 4. Actual RED / GREEN chronology
- Test name:
- RED root cause and exact output:
- Production files changed AFTER RED:
- GREEN result:
- Negative regression tests:

## 5. Browser projects
- Fake: executed journey, actual HTTP statuses, assertion/cookie proof
- Real: executed journey, actual HTTP statuses, assertion/cookie proof
- Virtual authenticator, network isolation, cleanup:

## 6. Workspace and repository gates
- Feature-enabled CI:
- PostgreSQL integration:
- Python tests:
- SQLx:
- fmt / Clippy / deny / architecture / release-features / diff:

## 7. Security and restore boundary
- Production Restore gate: CLOSED
- WORM Test X: BLOCKED / only actual result
- Restored sessions/factors, live sender fencing, first admin,
  maintenance zero-session and safe reopening: exact results

## 8. Blocker/decision
- What exactly prevents T474 completion:
- Is root cause demonstrated or hypothetical?
- Minimal owner authorization requested:
- What existing contracts must remain unchanged:

## 9. Next action
- Single focused test, exact command and expected finding:
- Strict STOP conditions:
```

---

## 19. فهرست تصمیم‌های قطعی Owner در یک نگاه

این فهرست برای یافتن سریع Authorizationهای سابق است؛ جزئیات/قیدهای کامل در فصل ۵، ۸ و ۹ آمده‌اند.

1. **T473**: اضافه‌کردن Exact, Dev-only `@axe-core/playwright` مجاز؛ `@playwright/test` نباید تغییر کند؛ Setup Test به معنی App Accessibility Acceptance نیست.
2. **Fake WebAuthn**: اصلاح Test-first Fake Adapter برای Options و Signed Assertions مرورگر مجاز، با Verify واقعی نه Mock Signature.
3. **`passkey.js`**: اصلاح Test-first Browser Bridge و `create/get` مجاز؛ Real Verifier و CSP حفظ شوند.
4. **OTP→Enrollment**: Proof مخصوص Enrollment فقط با Protected Invitation/Recovery Authorization؛ SignIn/Enrollment Non-interchangeable.
5. **Durable OTP Async Ack**: پذیرش HTTP پیش از Provider Send فقط بعد از Durable Commit؛ Worker مسئول Process/Outcome/Retry؛ Timing/Content Enumeration ممنوع.
6. **SMS Attempt Retention**: Unlink تا `min(terminal+24h, expiry+72h)`، Anonymous Aggregates 90 روز، Backup مستقل 30 روز، Audit تغییرناپذیر.
7. **Known Restore != Restart**: Pending Work بعد Restart عادی حفظ؛ Restored Pending/Proofs باطل؛ Gate Closed و Live Fencing قبل Reopen.
8. **Restored Admin Authority**: Restored Cookies/Passkeys/TOTP نباید معتبر شوند؛ Independent Owner Verification لازم؛ صرف `epoch++` کافی نیست.
9. **First Admin Restore**: `RestoreAuthorizeEnrollment` فقط Restricted Fresh Enrollment، بدون تغییر Bootstrap/Recover Contracts، بدون Full Session.
10. **Maintenance Enrollment**: `finish_maintenance` نباید Full Session Persist کند؛ مخفی‌کردن Cookie کافی نیست.
11. **Recovery Registry**: PostgreSQL مستقل از App Restore، Approval Consumption قبل Grant؛ Unknown Commit => Spent + Gate Closed.
12. **Anti-rollback WORM Journal**: Registry rollback خودش را تشخیص نمی‌دهد؛ Journal Immutable مستقل مرجع Approval Reservation؛ Test X نیاز به Resource واقعی دارد.
13. **Unavailable WORM**: Developer MinIO/Local/Ordinary PostgreSQL جایگزین نیست؛ Test X Blocked و Production Closed.
14. **T474 Scope Split**: Browser Fixture قابل‌ادامه در Workstream A، Restore Readiness در Workstream B؛ این تغییر تست‌های ناتمام را بی‌اعتبار نمی‌کند.
15. **Missing Restore Tests**: حذف/Ignore/Filter/Stub برای CI ممنوع؛ تا Build/Testing واقعی، T474 Unchecked.
16. **`url` Advisory**: ارتقای محدود `url 2.5.8→2.5.9` مجاز؛ بنا به گزارش بعدی Lockfile روی 2.5.9 و cargo-deny Pass بود؛ Blanket Advisory Waiver ممنوع.
17. **Latest Real 401**: ابتدا Focused Roundtrip/Precision Differential با Verifier unchanged؛ علت را ثابت کن، سپس Minimum Fix و Browser E2E.

---

## 20. آخرین وضعیت در یک صفحه؛ برای مرور بسیار سریع

```text
PROJECT:
  Tankhor / Admin Foundation / Rust Cargo Workspace
  specs/001-admin-foundation/
  Constitution v2.0.0 (reported)
  491 task IDs

TASKS:
  T468–T473 = COMPLETE
  T474 = FIRST INCOMPLETE
  T475 = NOT STARTED

BROWSER TOOLING:
  Playwright 1.65.1
  Chromium Headless Shell r1255 / 159.0.8154.6
  @axe-core/playwright 4.14.0
  axe-core resolved 4.14.1
  PLAYWRIGHT_BROWSERS_PATH=/tmp/opencode/tankhor-pw-browsers

LATEST E2E:
  python3 e2e/run-backend.py fake -> PASS 1/1
    Real delivered forms: OTP + TOTP -> protected audit
    NO browser passkey validation on fake
  python3 e2e/run-backend.py real -> FAIL 1/1
    Real OTP passed; WebAuthn registration attestation submitted
    POST /console/enrol/passkey/finish -> HTTP 401 (expected 303)
    No subsequent real passkey sign-in
  Isolated bridge + axe -> PASS 7/7

LATEST BUILD:
  Targeted app/fixture builds -> PASS
  Workspace CI -> FAIL compile exit 101 / zero tests
  Full PG integration -> FAIL compile exit 101 / zero tests
  Clippy full features -> blocked by restore test compile
  Python suite -> 13 failures of 25 tests
  fmt / deny / architecture / release-feature / diff -> PASS

FIVE COMPILATION-BLOCKING TEST TARGETS:
  3 restore authorization (mock/fake/Postgres):
    missing admin::application::restore_authorize_enrollment
  2 maintenance enrollment (passkey/TOTP):
    missing RestoreGrant / FakeState restore_enrollment_grants /
    finish_maintenance

HYPOTHESIS TO TEST:
  chrono nanoseconds vs PostgreSQL microseconds may break
  authenticated sealed ceremony bindings. Not yet proven.

IMMEDIATE NEXT ACTION:
  Genuine focused RealAdminAuthenticator/CeremonyRepository
  seal -> PostgreSQL commit -> independent read -> reopen
  differential test, then trace exact HTTP 401.
  Do not weaken real WebAuthn verifier.

RESTORE:
  Production Gate = CLOSED
  Independent WORM Journal = NOT CONFIGURED
  Test X = BLOCKED / NOT RUN
  Live worker fencing, old-factor/session denial, maintenance
  no-session, first-admin grant, safe reopening = NOT VERIFIED

COMPLETION:
  T474 CANNOT be checked with failing real E2E and workspace CI.
  T475 cannot start until T474 genuinely completes.
  Owner handles commits; no Git history operations by agent.
```

---

## 21. پایان سند و دستور به Hermes

**Hermes: این سند را به عنوان حافظهٔ گفت‌وگوی قبلی بخوان، نه تأییدیهٔ امنیت یا Patch Applied؛ سپس واقعیت را مستقیماً از Repository بسنج.** تمام تصمیم‌های قبلی برای این بوده‌اند که جلوی Shortcut امنیتی گرفته شود و ایجنت فقط پس از Genuine Evidence پیش برود.

در اقدام و گزارش‌های بعدی، Hermes باید به سه موضوع حساس باشد:

- **آخرین کد** چه چیزی را واقعاً انجام می‌دهد؟ (نه اینکه گزارش‌های قبلی چه می‌گفتند)
- **کدام Requirement** بر اساس فایل‌های حاکم واقعی الزام‌آور است و کدام استثنای Owner با Evidence ثبت شده؟
- **کدام Proof** واقعاً Runtime/Production است و کدام Compile-only/Setup/Fixture/Design-only؟

تا وقتی این سه تفکیک حفظ شوند، می‌توان پروژه را بدون بازگشت به بحث‌های طولانی همین جلسه ادامه داد.

**نقطهٔ تحویل:** `T474`, Real WebAuthn HTTP Finish `401`, focused PostgreSQL Ceremony Roundtrip Diagnostic. Production Restore Closed. Five Restore Test Targets Compile-failing. T475 Not Started. **نقطهٔ ورود فایل:** `./TANKHOR_HERMES_HANDOFF.md` داخل ریشهٔ واقعی Git؛ اسناد را با ابزار خواندن فایل Hermes مستقیماً از دیسک بخوان، بدون Upload.
