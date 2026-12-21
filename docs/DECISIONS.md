# DECISIONS

ADR cortos. Contexto → Decisión → Consecuencias. Toda suposición o conflicto vive acá.

## ADR-0001 · Edition 2021 + resolver 2
- **Contexto:** BLUEPRINT fija `edition = "2021"` y `resolver = "2"`; coincide con el workspace de NexusZT (verificado).
- **Decisión:** mantener el template tal cual.
- **Consecuencias:** Cargo ignora `default-features = false` en deps heredadas; los crates `no_std` declaran deps directas (gate `assert_no_std_paths`). Ver ADR-0005.

## ADR-0002 · URL del repositorio
- **Contexto:** el template del doc decía `github.com/jsonetech/SAZ-N`; el remoto real es `jsonetech/SAZN`.
- **Decisión:** corregir a `SAZN` en `Cargo.toml`.
- **Consecuencias:** el nombre con guion del doc es histórico; no copiarlo.

## ADR-0003 · Licencia: MIT (template) vs Apache-2.0 (LICENSE existente)
- **Contexto:** el repo ya traía `LICENSE` Apache-2.0; el template del workspace declara `license = "MIT"`.
- **Decisión:** conservar los tres archivos (`LICENSE` Apache-2.0, `LICENSE-APACHE`, `LICENSE-MIT`), declarar MIT en el manifest siguiendo el template, y marcar el conflicto.
- **Consecuencias:** 🔴 decisión humana pendiente (negocio/legales). Hasta resolverla no publicar en crates.io ni distribuir binarios.

## ADR-0004 · `cargo_metadata` y `anyhow` declarados en el workspace
- **Contexto:** el template de `xtask` los usa pero el template raíz no los declaraba. Sin declaración, `xtask` no compila.
- **Decisión:** agregarlos a `[workspace.dependencies]` (cargo_metadata 0.23, anyhow 1), verificados en crates.io.
- **Consecuencias:** el root sigue siendo el único árbitro de versiones.

## ADR-0005 · Deps directas en crates `no_std`
- **Contexto:** trampa verificada de edition 2021: `default-features = false` se ignora en deps heredadas; `nx-assurance/Cargo.toml` de NexusZT lo documenta.
- **Decisión:** `sazn-core`, `sazn-kkg` y `sazn-safety` declaran sus deps directamente, con `default-features = false`.
- **Consecuencias:** el gate de la regla 7 del `xtask` lo verifica; no heredar deps en esos crates aunque el resto sí herede.

## ADR-0006 · `nexus-acp`: fuente sin resolver
- **Contexto:** no se pudo verificar si `nexus-acp` está publicado en crates.io, tiene tag estable o solo se consume por path.
- **Decisión:** dejar la dependencia comentada con `⚠️ VERIFICAR`; `sazn-receipt` arranca vacío.
- **Consecuencias:** 🔴 bloquea R8. Si solo existe por path/git, es decisión humana cómo fijarla (tag, pin de commit).
- **Resolución (2026-12-19):** el humano eligió path local. Se usa `nexus-acp = { path = "C:/Users/sonet/Documents/GitHub/NexusZT/crates/nexus-acp", version = "0.1" }` (v0.1.0, Apache-2.0). Es la única copia en la máquina. Desbloquea R8; el path es específico de esta máquina y debe documentarse para otros entornos.
- **Actualización (2026-12-21):** una revisión externa señaló que el path local no es reproducible por terceros y que TRUST.md seguía diciendo «sin resolver». Se reemplaza por el pin de git: `nexus-acp = { git = "https://github.com/jsonetech/NexusZT", rev = "8b11b467d1cb", version = "0.1" }`, verificado compilando `cargo check -p sazn-nexus -p sazn-receipt`. La licencia Apache-2.0 ya está permitida por deny.toml.

## ADR-0007 · Leptos 0.7 marcado para verificar
- **Contexto:** el template fija `leptos = "0.7"` sin confirmar la versión estable actual.
- **Decisión:** no usar Leptos hasta R10; verificar la versión estable antes (`cargo search leptos`).
- **Consecuencias:** ninguna en R0–R9.

## ADR-0008 · `docs/TRUST.md` y `docs/SOCIAL.md` como índices
- **Contexto:** el contrato exige ambos archivos, pero su texto canónico ya vive dentro de `SAFETY.md` (§ TRUST) y `DESIGN.md` (§ SOCIAL).
- **Decisión:** crear ambos como índices que apuntan a la sección canónica en lugar de duplicar contenido (la duplicación diverge).
- **Consecuencias:** una sola fuente de verdad; los índices se actualizan si cambia la sección.

## ADR-0009 · `print_stdout` local en `xtask`
- **Contexto:** Cargo no permite `[lints] workspace = true` junto con overrides por lint.
- **Decisión:** `xtask` hereda los lints del workspace y la salida del gate se permite con `#[allow(clippy::print_stdout)]` en una función documentada.
- **Consecuencias:** el estándar de lints no se relaja globalmente.

## ADR-0010 · Avisos de "unused workspace dependency"
- **Contexto:** `cargo check` avisa por deps del workspace aún no consumidas (37 avisos en R0).
- **Decisión:** mantenerlas: llegan con las fases siguientes. Son warnings de Cargo, no errores.
- **Consecuencias:** ruido esperado hasta que cada crate las consuma.
- **Actualización (2026-12-21):** a pedido del usuario se corrigieron todos los warnings: las 9 deps del workspace sin uso se eliminaron del `Cargo.toml` raíz y se re-agregan con versión verificada cuando una fase las consuma. El único aviso restante es el de futuro rechazo de `proc-macro-error2 v2.0.1`, transitivo de `leptos_macro`/`reactive_stores_macro`/`syn_derive` - no corregible desde este repo. `ci: OK`.

## ADR-0011 · `deny.toml` propio
- **Contexto:** sin configuración, `cargo deny check licenses` rechaza todas las licencias (allowlist vacía por defecto).
- **Decisión:** allowlist explícita (MIT, Apache-2.0, BSD, ISC, Unicode-3.0, Zlib, CC0, MPL-2.0, Unlicense), `wildcards = "deny"` y registro/git desconocidos denegados.
- **Consecuencias:** toda licencia nueva requiere entrada aquí y justificación; coincidencias no usadas avisan pero no fallan.

## ADR-0012 — Desviaciones de API de R3 respecto del bosquejo de SAFETY.md
- **Contexto:** el bosquejo usa división entera con `/` y casts `as` (prohibidos por los lints del workspace: `integer_division`, `cast_possible_truncation`) y campos públicos en `Quantity`.
- **Decisión:** conservar la API y semántica documentadas con campos privados, `Quantity::new -> Result<Self, CoreError>`, `checked_mul`/`checked_div` en lugar de `mul`/`div`, `div_euclid` sobre magnitudes no negativas, y conversión de µl a cucharadas a 15 ml por cucharada en `round_culinary`.
- **Consecuencias:** los llamadores se adaptan; el contrato observable no cambia.

## ADR-0013 - Licencia CDLA-Permissive-2.0 de `webpki-roots`
- **Contexto:** `cargo deny` falla en R6 porque `webpki-roots` (cadena TLS de `sqlx`/`reqwest`) usa CDLA-Permissive-2.0, una licencia permisiva de datos que no estaba en la allowlist.
- **Decisión:** agregar `CDLA-Permissive-2.0` a `[licenses].allow` en `deny.toml`; es permisiva y compatible con los objetivos del proyecto.
- **Consecuencias:** la allowlist crece solo para esta dependencia de TLS; toda licencia nueva sigue requiriendo entrada aquí.

## ADR-0014 - Licencia BSL-1.0 de `xxhash-rust`
- **Contexto:** R10 agrega `leptos`/`server_fn`, que arrastran `xxhash-rust` bajo Boost Software License 1.0; `cargo deny` la rechazaba.
- **Decisión:** agregar `BSL-1.0` a `[licenses].allow` en `deny.toml`; es una licencia permisiva compatible.
- **Consecuencias:** allowlist actualizada; cualquier licencia nueva sigue pasando por este registro.

## ADR-0015 - `cargo fmt` acotado a los paquetes del workspace
- **Contexto:** `cargo fmt --all` también recorre la dependencia local por ruta `nexus-acp` (checkout de NexusZT con archivos CRLF), así que el gate de formato falla por un repo externo que no controlamos.
- **Decisión:** `scripts/ci.ps1` formatea solo los paquetes de SAZN con `-p` explícitos; el checkout externo no se modifica.
- **Consecuencias:** el gate sigue siendo estricto para nuestro código; al agregar un paquete al workspace hay que sumarlo a la lista del script.

## ADR-0016 - Fuente git permitida para `nexus-acp`
- **Contexto:** el pin de git de `nexus-acp` (ADR-0006, actualización 2026-12-21) hace que `cargo deny check sources` falle: `deny.toml` usa `unknown-git = "deny"` y no había ninguna fuente git permitida.
- **Decisión:** agregar `allow-git = ["https://github.com/jsonetech/NexusZT"]` en `[sources]` de `deny.toml`; cualquier otra fuente git sigue prohibida.
- **Consecuencias:** la cadena de suministro queda acotada a un repo conocido y pineado por rev; nuevas fuentes git requieren otra entrada acá.

## ADR-0017 - Verified Cook como hecho del servidor
- **Contexto:** `verified_cooks` no tenía vínculo con la cuenta y el gate de "Verified Cook" vivía solo en la UI: un cliente podía fabricarlo (misma clase de defecto que el motor de seguridad en el teléfono de SAZ-N).
- **Decisión:** `0004_verified_cooks_account.sql` agrega `uid` (FK a usuarios, ON DELETE CASCADE) a `verified_cooks`; `POST /api/reviews` exige un cook verificado del servidor (`completed` + `all_members_safe` + `feedback_present`) y responde 403 `VERIFIED_COOK_REQUIRED` si falta; `POST /api/verified-cooks` crea el registro verificando que la receta exista, sea del llamador y que la evaluación de seguridad almacenada tenga a todos los miembros SAFE; `RecipeDetail.review` expone `ReviewEligibility { recipe_ref, can_review }` y la UI solo muestra el formulario con `can_review`. La identidad de receta es el UUID canónico de `recipes.id` hasta que los espacios de id converjan.
- **Consecuencias:** `completed` y `feedback_present` siguen siendo afirmaciones del cliente (Cook Mode corre offline, no hay sesión de cocción persistida en el servidor); la membresía del hogar no está modelada: solo el dueño de la receta puede registrar un cook hasta que exista tabla de hogar/miembros. Todo documentado en `verified_cooks.rs`.
- **Actualización (2026-12-21):** `completed` y `feedback_present` ya no son afirmaciones del cliente: `0005_cook_sessions.sql` persiste la sesión de cocción y `POST /api/verified-cooks` los deriva de ella (ver ADR-0018).

## ADR-0018 - Sesión de cocina persistida en el servidor
- **Contexto:** la revisión externa señaló que `completed` y `feedback_present` de Verified Cook seguían siendo afirmaciones del cliente: Cook Mode corre offline y no había sesión de cocción en el servidor.
- **Decisión:** `0005_cook_sessions.sql` crea `cook_sessions` (dueño, receta, progreso entero, `completed_at`, feedback) con un índice único parcial de una sesión abierta por cuenta+receta y `verified_cooks.cook_session_id` único (anti-replay). Endpoints OIDC de inicio/progreso/feedback/cierre en `sazn-server::cook_sessions`; el cierre lo decide el servidor desde el estado retenido (409 `COOK_NOT_COMPLETE` si el paso más lejano no cubre el último paso declarado por la receta). `POST /api/verified-cooks` recibe `{recipe_id, cook_session_id, rating_centi}` y lee `completed`/`feedback_present` de la fila de sesión. `sazn-web` gana `RemoteCookStore` sobre el store local con un seam `CookSync` fire-and-forget (Cook Mode nunca se bloquea, RS-08).
- **Consecuencias:** el hecho queda en el servidor; el mirror web no envía nada hasta que `CookSession.recipe_ref` lleve el UUID de servidor (los espacios de id de receta aún no convergen); los pasos marcados por el cliente se guardan pero no se confían; E2E de navegador del mirror pendiente.

## ADR-0019 - Hogares y miembros como hecho del servidor
- **Contexto:** `verified_cooks` referenciaba el hogar solo por hash y la pertenencia no era verificable; la tesis social «seguro por miembro» descansaba en una evaluación cuyo hogar no se podía comprobar.
- **Decisión:** `0006_households_members.sql` modela `households` y `household_members` (un hogar por cuenta, exactamente un owner, máximo 6 miembros, membresía por subject OIDC, sin invitaciones por email); `POST /api/verified-cooks` exige que el llamante pertenezca al hogar de la receta (no miembro → 404) y mantiene el check all-SAFE sobre la evaluación almacenada, más el conteo de veredictos por miembro; `household_ref` = SHA-256(dominio ‖ household_id ‖ uid) con sal por usuario (SAFETY.md).
- **Consecuencias:** la exportación GDPR incluye hogares; el borrado nunca se bloquea (el hogar del owner se transfiere al miembro más antiguo o se elimina si queda vacío); la identidad miembro↔veredicto del motor sigue sin poder verificarse hasta que el motor guarde una referencia de miembro (un reemplazo de miembro del mismo tamaño es indetectable, documentado en `verified_cooks.rs`). Resuelto por ADR-0020 (`member_ref` en los veredictos).

## ADR-0020 - Identidad de miembro en los veredictos
- **Contexto:** el gate de Verified Cook comparaba solo la cantidad de veredictos con la cantidad de miembros; un reemplazo de miembro del mismo tamaño (p. ej. Luis sin alergias → Marta con alergia a frutos secos) pasaba con una evaluación SAFE obsoleta.
- **Decisión:** `sazn_proto::MemberVerdict` lleva `member_ref: Option<[u8; 32]>` = SHA-256("sazn.member_ref.v1" ‖ household_id ‖ uid) (hash, nunca el uid en claro; alineado con SAFETY.md §8); el gate exige todos los veredictos SAFE, referencia presente en cada uno, multiconjunto de referencias igual al set actual de `household_members` (altas, bajas, swap y duplicados rechazan; el alias no participa) y `evaluated_at_epoch_s` no anterior al alta más reciente de membresía; sin migración (el JSONB de la evaluación se extendió y `household_members.created_at` ya existe).
- **Consecuencias:** una evaluación legacy sin referencias se trata como re-evaluar, nunca como verificada; rechazos de identidad u obsolescencia devuelven 409 `COOK_NOT_VERIFIED` (los de seguridad siguen en 403 `SAFETY_NOT_VERIFIED`); cambios de restricciones posteriores a la evaluación no se detectan hasta que se persistan (documentado en `verified_cooks.rs`); el chequeo no está serializado contra mutaciones concurrentes de membresía; timestamps con granularidad de segundos.

## ADR-0021 - Restricciones de miembro persistidas
- **Contexto:** la identidad de miembros y la sesión de cocina eran hechos del servidor (ADR-0018/0020), pero el input que decide `SAFE`/`WARNING` - las alergias, dietas y demás restricciones - entraba por la petición: no era un hecho del servidor, y una evaluación podía describir un hogar que ya cambió.
- **Decisión:** `0007_member_constraints.sql` persiste `member_constraints` con FK compuesta `(household_id, member_uid) → household_members(household_id, uid)` (la PK natural ya existe; sin id surrogate duplicado), `kind` = nombre serde de `sazn_safety::Severity` y `severity` = su rango HCS 0..=5 con CHECK que impide que nombre y rango discrepen, `allergen` validado contra el set cerrado de `sazn_kkg::Allergen` en la API (la regla «obligatorio para allergy/intolerance» sí queda en el CHECK), `modified_at` protegido por trigger, y `recipes.constraints_snapshot_at` guarda el instante usado al evaluar; `sazn-server::constraints` expone GET/PUT OIDC (el miembro edita lo propio, el owner administra el hogar, no-owner 403, ajeno 404) y `constraints_are_fresh` entra en el gate de `verified_cooks` (409 `COOK_NOT_VERIFIED` si la evaluación es anterior al MAX actual).
- **Consecuencias:** borrar restricciones no invalida una evaluación hecha bajo restricciones más estrictas (no puede volverse insegura); un PUT idéntico es no-op para no invalidar evaluaciones; la evaluación del motor aún no está cableada a `/api/safety/evaluate` (sin caller de `record_evaluation_snapshot`), documentado en el módulo; la exportación GDPR incluye solo las restricciones del propio llamante.

## ADR-0022 - k-anonimato del tally y los dos números del RS-29
- **Contexto:** un tally agregado de un hogar de 2-6 personas con un warning, ciudad y restricción es reidentificable; y el conteo de cocciones verificadas (VCR) agrega hogares con otras restricciones, así que fusionarlo con la seguridad del hogar del lector es un endoso implícito que no transfiere.
- **Decisión:** `sazn-server::tally` define `MIN_K = 50` y `may_publish_tally` fail-closed (`TallySuppressed` con el tamaño observado para auditoría, nunca publicado), y `RecipeTrustDisplay { verified_cooks, your_household_status }` mantiene separados el conteo y el estado actual del hogar del lector.
- **Consecuencias:** ningún agregado se publica sin censo ≥ 50 hogares; la insignia de seguridad nunca se deriva del conteo de cocciones (RS-29).

## ADR-0023 - Registro de kinds y payloads de recibo
- **Contexto:** `sazn-receipt` solo tenía `SAFETY_EVALUATION_KIND`; cada feature nueva del documento de handoff SAZN×NexusZT necesita un kind en enum cerrado, y los payloads no pueden llevar floats (`canonical_strict` los rechaza) ni bools que el cliente pueda aseverar.
- **Decisión:** `ReceiptKind` es un enum cerrado de 9 variantes con códigos `u32` estables (`from_code` fail-closed con `UnknownKind`) y `proves()` que declara qué prueba cada kind (nunca corrección: solo autoría, fecha y posición); `SAFETY_EVALUATION_KIND` se deriva de `ReceiptKind::SafetyEvaluation.as_str()` (una sola fuente). Los payloads (`VerifiedCookAttestation`, `CookAlongAttestation`, `ChallengeWinnerAttestation`, `SubstitutionAttestation`, `HeritageAttestation`, `DeletionAttestation`, `CollectiveCertificateAttestation`) usan solo enteros y strings: el Verified Cook nombra `cook_session_id` y el `completed_at_epoch_s` derivado por el servidor en vez de un bool de completado, y `uuid::Uuid` se reemplaza por `OpaqueId([u8; 16])` porque `uuid` no está en la allowlist de `sazn-receipt` (regla 6 de xtask) y su feature `v4` requiere shim en wasm32; el servidor convierte con `Uuid::from_bytes`.
- **Consecuencias:** `CentiStars`, `MicroUsd` y `ConfidenceBp` se reexportan de `sazn-core::num` (sin duplicar); `SUBSTITUTION_THRESHOLD_CENTI: u16` porque los campos son privados sin constructor const; `all_members_safe: bool` se conserva por ser snapshot del servidor cubierto por su firma, no aserción del cliente; agregar un kind es un cambio de esquema deliberado y versionado, nunca un string nuevo en runtime.

## ADR-0024 - Sello de verificación visible
- **Contexto:** el bundle verificable ya existía (`sazn-receipt::VerdictBundle`, CLI `sazn-verify`, `verify-bundle.sh`), pero el usuario no veía qué prueba el recibo y podía confundirlo con una garantía de corrección.
- **Decisión:** `sazn_proto::SealView` expone solo hechos de visualización (id corto del recibo, fecha, engine, posición hoja/árbol, anclado sí/no, URL del bundle) y `sazn-web::VerificationSeal` los muestra con el texto de límite fijo en es/ca/en: prueba que SAZN emitió el veredicto en esa fecha, no que el veredicto sea correcto.
- **Consecuencias:** la insignia nunca implica corrección; el sello es una superficie de lo que ya existe, sin kind nuevo; la descarga del bundle habilita verificación de terceros offline.

## ADR-0025 - Recibo de Verified Cook derivado de la base y cliente de sellado
- **Contexto:** el payload `VerifiedCookAttestation` (ADR-0023) necesitaba un emisor que no pudiera aseverar nada del cliente, y `sazn-nexus` no tenía la llamada de sellado; además la atestación debe enlazar el recibo de seguridad que la hizo posible y ninguna columna guardaba su id.
- **Decisión:** `sazn-nexus::post_receipt(kind, payload)` envía `{kind_code, payload}` a `/v1/acp/receipt` con el bearer existente y valida el `SealedReceipt` (id no nulo, firma de 64 bytes, hoja dentro de árbol no vacío); `sazn-server::verified_cook_receipt::issue()` verifica en orden desde la base - sesión completada de la cuenta+receta, evaluación almacenada con todos los miembros SAFE, membresía vigente (ADR-0020), restricciones frescas (ADR-0021) y rating de feedback - construye la atestación solo con hechos almacenados y la sella a través de `ReceiptSealer` (implementación para `NexusClient`, fake en tests); la migración `0008_safety_receipt_id.sql` agrega `recipes.safety_receipt_id`.
- **Consecuencias:** anti-replay por el índice único de `cook_session_id` (23505 → `AlreadyAttested`); `IssueError` tiene códigos estables; `issue()` no tiene caller de producción hasta que exista el endpoint de recibo en NexusZT, haya cliente/bearer configurado en el servidor y la evaluación se persista con `safety_receipt_id`/`constraints_snapshot_at` (documentado en el módulo). Resuelto por ADR-0026 (caller de producción config-gated).

## ADR-0026 - Caller de producción de `issue()` y pin `nexus-acp` 7997a4d
- **Contexto:** NexusZT ya expone `POST /v1/acp/receipt` (nexus-gateway `routes/receipts.rs`, merge 6bd0888; main actual `7997a4d`), así que el pin de `nexus-acp` (`8b11b467d1cb`) quedó atrás y `issue()` no tenía quien lo invocara; `AppState` no tenía sealer ni bearer configurados.
- **Decisión:** pin `nexus-acp` a `7997a4d` (verificado con `git ls-remote`; sin adaptación de API, solo adiciones `ReceiptKind::code/from_code`); `post_receipt` decodifica la forma real de la respuesta del endpoint (claves camelCase hex: `receiptId`, `leafIndex`, `treeSize`, `signature`, `prevHash`), con `SealedReceipt::receipt_id_hex()`; `AppState.sealer: Option<Arc<dyn ReceiptSealer>>` se construye desde config (`SAZN_NEXUS_TOKEN` redactado es el interruptor; `SAZN_NEXUS_BASE_URL` conserva su default documentado); `POST /api/verified-cooks` ejecuta `issue()` cuando hay sealer y devuelve `receipt_id_hex`/`leaf_index`/`tree_size` en la respuesta, o conserva `record()` sin configurar (degradación documentada); `AppError::Nexus` mapea 504/502/503 con código `RECEIPT_NOT_SEALED` sin exponer el mensaje del sidecar.
- **Consecuencias:** `ci: OK`; los tests Postgres nuevos compilaron pero no se ejecutaron en esta corrida (sin Postgres disponible); el sellado real queda bloqueado hasta que el registro de kinds de NexusZT admita `VerifiedCook` (hoy el endpoint acepta solo `Decision` (1) y `AuditGap` (3); el código 2 se decodifica como `Observation` y se rechaza como no atestable - cambio del lado NexusZT); `record_evaluation_snapshot` sigue sin caller porque `/api/safety/evaluate` es un stub que no computa ni guarda nada (estampar el snapshot actual sobre una evaluación vieja sería afirmar algo falso).

## ADR-0027 - Códigos de kind alineados con el registro upstream de `nexus-acp`
- **Contexto:** `VerifiedCook` usaba el código 2 en el registro propio de `sazn-receipt`, pero el registro cerrado de `nexus-acp` asigna 2 a `Observation`, 3 a `AuditGap` y 6 a `VerifiedCook` (admitido en NexusZT PR #59): el gateway decodificaba el recibo de SAZN como otro kind y lo rechazaba como no atestable.
- **Decisión:** `ReceiptKind::VerifiedCook` = 6 (código upstream); `SafetyEvaluation` conserva 1; los kinds propios de SAZN pasan al rango privado 100-106 (`CookAlongParticipant` 100, `ChallengeWinner` 101, `SubstitutionVerified` 102, `AnswerVerified` 103, `HeritageRegistration` 104, `AccountDeletion` 105, `CollectiveCertificate` 106) para que una variante upstream futura no colisione; los códigos 2 (`Observation`) y 3 (`AuditGap`) quedan ajenos. Pin `nexus-acp` a `7ecc7b4` (HEAD de NexusZT verificado con `git ls-remote`).
- **Consecuencias:** el recibo de Verified Cook ya cruza el gateway con el kind correcto; los códigos propios no se cruzan con el registro upstream (rechazo tipado si algún día se envían); renumerar ahora no rompe nada publicado (registro v0.1); `ci: OK`.
- **Actualización (2026-12-21):** pin `nexus-acp` `7ecc7b4` -> `bb21068` (HEAD de NexusZT verificado con `git ls-remote`; solo guards de profundidad canónica upstream, sin cambio de API; `ci: OK`).

## ADR-0028 - Servidor MCP en Rust (`sazn-mcp`)
- **Contexto:** se pidió exponer herramientas de SAZN como servidor MCP en Rust (el SDK MCP de Swift es para el cliente móvil, no para esto). El servidor no puede tocar `sazn-kkg` ni `sazn-safety`.
- **Decisión:** nueva crate `sazn-mcp` con servidor MCP por stdio (JSON-RPC 2.0: `initialize`, `ping`, `tools/list`, `tools/call`, notificaciones sin respuesta; errores de protocolo tipados -32601/-32602/-32700 y errores de herramienta como contenido con `isError`). Herramientas respaldadas solo por crates públicas: `normalize_text`, `parse_quantity`, `detect_times`, `detect_temperatures`, `scale_ingredient`, `convert_units` (de `sazn-core`) y `verify_bundle` (de `sazn-receipt`). Salidas enteras o string (RS-04), nunca floats. La salida usa escritores de std con `writeln!` porque el workspace niega `print_stdout`/`print_stderr`. El paquete se agregó a la lista de `cargo fmt` de `scripts/ci.ps1` (ADR-0015).
- **Consecuencias:** una herramienta futura que necesite conocimiento secreto debe llamar a la API HTTP de `sazn-server`, nunca enlazar kkg/safety (documentado en la crate); el servidor es hermético y testeable sin red (35 tests). `sazn-mcp` está en las listas `clients` de `assert_no_secret_in_client` y `assert_client_has_no_server_deps` (xtask), así que la regla es mecánica y no solo documental; hoy no necesita excepción porque no usa `tokio` (stdio con `std`), y si lo agregara el gate fallaría hasta decidirlo explícitamente.

## ADR-0029 - Escritor de producción de la evaluación de seguridad
- **Contexto:** `/api/safety/evaluate` era un stub que no computaba ni guardaba nada: `record_evaluation_snapshot`, las columnas `recipes.safety_evaluation`/versiones/`safety_receipt_id` (migración 0008) y `load_evaluation` no tenían escritor, e `issue()` (ADR-0025) no podía tener éxito en producción porque la evaluación almacenada que exige nunca se persistía.
- **Decisión:** `sazn-server::safety_evaluation` implementa el escritor en una transacción: carga y autoriza la receta, resuelve los ingredientes por `sazn-kkg`, arma los inputs del motor con `sazn_safety::ConfidenceSource` + `run_sanity`, lee miembros del hogar y restricciones en un solo snapshot, corre `sazn_safety::evaluate`, sella la `SafetyAttestation` (`ReceiptKind::SafetyEvaluation`) cuando hay `ReceiptSealer` configurado y persiste veredicto + versiones de engine/knowledge + receipt id + `constraints_snapshot_at` = `max(modified_at)` de las filas realmente leídas en la misma transacción. `handlers::safety_evaluate` devuelve la evaluación almacenada, la versión de knowledge y el receipt id, o la degradación documentada `NEXUSZT_NOT_CONFIGURED` sin sealer. Fail-closed: 404 para receta ajena, 422 `EVALUATION_INPUT_UNREADABLE`, `RECEIPT_NOT_SEALED` con la fila intacta y 409 `RECIPE_CHANGED` por revisión con bloqueo. Idempotencia por update-in-place: veredicto idéntico + mismo snapshot/versiones/instante de membresía se reusa sin un segundo recibo.
- **Consecuencias:** la cadena de hechos del servidor queda alimentada en producción; los perdedores concurrentes pueden dejar un recibo huérfano en el log append-only (mismo residuo que el camino de Verified Cook); pendiente el sidecar NexusZT vivo (los tests usan fakes); el pin `nexus-acp` quedó en `bb21068`.
- **Actualización (2026-12-21):** la elección original de no escribir fila ante un fallo de sellado se reconcilió con el contrato canónico: `docs/SAFETY.md` (sección TRUST, con precedencia sobre BLUEPRINT) y `DESIGN.md` exigen entregar la evaluación SIN sello, marcada, nunca como verificada. Ahora cualquier fallo de sellado persiste la fila con `safety_receipt_id = NULL` y la respuesta lleva `receipt_absent_reason = "SEAL_FAILED"` (200); el fail-closed queda en el eslabón del recibo (`issue()` exige `safety_receipt_id`, 403 ATTESTATION_NOT_POSSIBLE); y una fila sin sello no se reusa mientras hay sealer (rev + 1 en el reintento).

## ADR-0030 - Sellado idempotente por clave de evaluación pendiente
- **Contexto:** `safety_evaluation::evaluate_and_store` sella ANTES de escribir la fila del veredicto (el receipt id es una columna de esa escritura). Si el sello tuvo éxito y la escritura falló (conflicto de revisión, conexión caída), el recibo quedaba huérfano en el log append-only de NexusZT: ya estaba encadenado y el reintento sellaba una segunda hoja para la misma evaluación.
- **Decisión:** `0009_pending_receipts.sql` agrega `pending_receipts` (FK cascada a `recipes`, `constraints_snapshot_at` nullable, checksum de la receta, versiones de engine/knowledge, evaluación JSONB, `receipt_id BYTEA` con CHECK de 32 bytes, `sealed_at`; único `NULLS NOT DISTINCT (recipe_id, constraints_snapshot_at, recipe_checksum)`). Antes de sellar, `seal_stage` lee la fila pendiente de esa clave; si las versiones coinciden, la evaluación normalizada es igual a la fresca (el mismo helper `normalized` que usa `reusable()`) y el instante sellado no es anterior al alta de membresía más reciente, se REUSAN la evaluación sellada y su receipt id y el sealer no se llama. Tras un sello exitoso la fila se upsertea (`ON CONFLICT ON CONSTRAINT ... DO UPDATE`) antes de `store`, y `store` la borra dentro de la misma transacción que escribe el veredicto. Una escritura nula (409 `RECIPE_CHANGED`, 404) borra la fila pendiente; un error transitorio de base la deja para el reintento. `reusable()` y la degradación por fallo de sellado (`SEAL_FAILED`, sin sello, 200) no cambian.
- **Desviaciones del plan, documentadas en el código:** la fila pendiente solo se consulta y se registra cuando hay sealer configurado; el guard `latest_join_epoch_s` espeja la condición de `reusable()`; `store` ahora escribe `safety_evaluated_at` desde el `evaluated_at_epoch_s` de la propia evaluación (para un recibo reusado, el instante sellado: documento y columna nunca discrepan); un `record_pending` fallido propaga el error; una limpieza de fila pendiente fallida solo se loguea y no enmascara el error original.
- **Consecuencias:** un reintento tras un fallo transitorio reusa el recibo en vez de sellar otra hoja (test: una sola llamada al sealer en dos intentos, receipt 07 reusado; checksum cambiado re-sella, 08; rama `ON CONFLICT DO UPDATE` cubierta). Residuos: dos peticiones concurrentes pueden sellar ambas antes de que una gane la fila de la receta (la perdedora recibe 409 y su recibo no queda atribuido al veredicto); la deduplicación real entre procesos exige que el gateway deduplique envíos, un cambio de contrato del lado NexusZT. Un crash entre el sello y el upsert pendiente aún puede dejar un recibo huérfano (mucho más angosto que antes). Una fila pendiente cuya receta cambió de contenido nunca se reusa (el checksum es parte de la clave) y permanece hasta que se borren la receta o la cuenta (cascada). Verificado con `ci: OK` y la suite Postgres 45/45 sobre Postgres 16.16, migración 0009 incluida.

## ADR-0031 - Actualización de dependencias a la última estable
- **Contexto:** el template de `BLUEPRINT.md` fijó las versiones iniciales y varias quedaron atrás. El 2026-12-21 se pidió subir todas las dependencias directas a la última estable disponible, sin adoptar release candidates. El `Cargo.toml` raíz es el único árbitro de versiones (AGENTS.md).
- **Decisión:** actualizar las declaraciones del `Cargo.toml` raíz y resolver con `cargo update` a las últimas estables verificadas:
  - `governor` 0.8.1 -> 0.10.4 (rate limit)
  - `hickory-resolver` 0.25.2 -> 0.26.4 (DNS del guard SSRF): `builder.build()` pasó a ser falible; el error se mapea a `SsrfError::Dns` en `ssrf.rs`
  - `hmac` 0.12.1 -> 0.13.0: requirió `use hmac::KeyInit` en `billing/webhook.rs`
  - `leptos` 0.7.8 -> 0.8.23: la última ESTABLE; `0.9.0-rc2` existe pero es RC y NO se adoptó
  - `reqwest` 0.12.28 -> 0.13.5: upstream eliminó las features `rustls-tls`/`webpki-roots`; ahora se usa `rustls`, que resuelve `rustls-platform-verifier` (store de confianza del sistema operativo) en vez de un bundle de raíces
  - `scraper` 0.20.0 -> 0.29.0
  - `sha2` 0.10.9 -> 0.11.3
  - `tower-http` 0.6.11 -> 0.7.1
  - `tokio` 1.54.2 -> 1.55.0 y `libc` 0.2.191 -> 0.2.192 (vía `cargo update`)
  - `sqlx` 0.8.6 -> 0.9.1: las 0.9.x declaran `rust-version = "1.94.0"`, por encima del MSRV declarado del workspace (1.90). Es una decisión humana aceptada (se sube igual), con la consecuencia de que el `rust-version` declarado debería subirse a 1.94; la toolchain instalada (1.100.1) compila sin problema.
  - `nexus-acp` sin cambio: el pin `bb21068` ya era HEAD de NexusZT (verificado con `git ls-remote`), no hay nada que mover
  - El resto de las dependencias directas ya estaba en su última estable
- **Consecuencias:** verificado con `ci: OK` (los seis comandos del DoD) y el build wasm32 del hydrate de `sazn-web` antes del bump de sqlx; queda pendiente de re-ejecución tras sqlx 0.9.1. La suite de integración Postgres NO se re-ejecutó tras el bump (Postgres local detenido, `DATABASE_URL` sin definir): la última corrida (45/45) es anterior y no cubre estas versiones. `deny.toml` con `multiple-versions = "warn"` reporta majors duplicados transitivos (`sha2` 0.10.9+0.11.3, `hmac` 0.12.1+0.13.0, `reqwest` 0.12.28+0.13.5, `tower-http` 0.6.11+0.7.1; las versiones viejas quedan de lado de `oauth2`/`openidconnect`, `leptos` (`wasm_split`) y las dependencias internas de `reqwest`) y `cargo deny` pasaba con el árbol previo a sqlx 0.9.1 (pendiente de re-ejecución). `webpki-roots` 1.0.12 sigue en el árbol (sqlx 0.9.1 y reqwest 0.12.28 vía openidconnect), así que la decisión de licencia de ADR-0013 sigue vigente. Sigue el aviso de futuro rechazo de `proc-macro-error2 v2.0.1` (transitivo de los macros de Leptos, no corregible desde este repo). El cambio de fuente de confianza TLS de `reqwest` es el de mayor impacto de comportamiento: el cliente HTTP del servidor ahora valida contra el store del sistema operativo. Toolchain: rustc/cargo 1.100.1 (2026-11-25) es la última estable instalada; 1.101.0 está anunciada para 2026-12-24 y aún no se publicó; el MSRV del workspace sigue en 1.90. El template de `Cargo.toml` de `BLUEPRINT.md` (y el snippet de `SAFETY.md`) siguen listando las versiones viejas: son contrato del usuario y no se editaron acá; queda reportado como contradicción.

## ADR-0032 - Correcciones de accesibilidad encontradas por el harness E2E
- **Contexto:** el harness E2E de navegador (ejemplo `ssr_preview` de `sazn-web` + suite Playwright/axe en `e2e/`) corre el escaneo de axe a fuerza completa, sin excluir reglas, sobre las páginas SSR reales: 5 rutas x 3 locales x 3 temas, 45 escaneos. Encontró dos defectos reales en la app: (1) `SafetySnapshot` colocaba `dt`/`dd` dentro de un `div[role=group]` hijo directo de `<dl>`, rompiendo la estructura de lista de definiciones (regla axe `definition-list`/`dlitem`, severidad serious); (2) el palette forzado de Cook Mode (fondo oscuro) conservaba `--brand-text` en #9A3412, un contraste de 2.65:1 sobre #0F0D0A.
- **Decisión:** corregir el código de la app, nunca debilitar el gate. (1) `SafetySnapshot` se reestructura como grupo etiquetado que envuelve su propio `<dl class="safety-snapshot__terms">`, más un reset de margen en `app.css`; (2) `tokens.css` agrega `--brand-text:#FB923C` dentro del override `:root[data-cook="true"]`. Los extras de query del harness (`?state=`, `?eligible=0`, junto con `?lang/?theme/?servings/?q`) son glue del harness documentado en `ssr_preview`, no contrato de producto.
- **Consecuencias:** el gate axe queda a fuerza completa (0 serious/critical en los 45 escaneos) y Playwright/axe quedan instalados fuera del repo para futuras corridas; las interacciones reales (tick de timers, wake lock, reanudación offline) siguen sin poder probarse E2E hasta que exista el montaje hydrate en el preview (hoy `test.fixme` con motivo).

