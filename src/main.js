"use strict";
/**
 * TuneX — логика интерфейса.
 *
 * Общение с бэкендом через window.__TAURI__.core.invoke
 * (withGlobalTauri = true, сборщика не требуется).
 * Строгая типизация: без any, все ответы бэкенда приведены к интерфейсам.
 */
function invoke(cmd, args) {
    const bridge = window.__TAURI__;
    if (!bridge) {
        return Promise.reject(new Error("Интерфейс запущен вне оболочки Tauri"));
    }
    return bridge.core.invoke(cmd, args);
}
/* ── Подписи интерфейса ─────────────────────────────────────────────── */
const RISK_LABELS = {
    safe: "Безопасно",
    cautious: "Осмотрительно",
    advanced: "Продвинутым",
};
const CATEGORY_LABELS = {
    system: "Система",
    services: "Службы",
    responsiveness: "Игры и отклик",
    network: "Сеть",
    privacy: "Приватность",
};
const STATE_LABELS = {
    default: "По умолчанию",
    applied: "Применено",
    revert_pending: "Требуется откат",
};
/* ── Состояние интерфейса ───────────────────────────────────────────── */
const ui = {
    tweaks: [],
    states: new Map(),
    // null = права ещё проверяются; false = режим просмотра.
    elevated: null,
    category: "all",
    query: "",
    busy: false,
};
/* ── Хелперы DOM ────────────────────────────────────────────────────── */
function el(tag, className) {
    const node = document.createElement(tag);
    if (className)
        node.className = className;
    return node;
}
function svgIcon(paths) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    svg.innerHTML = paths;
    return svg;
}
const ICON_CHEVRON = '<polyline points="9 18 15 12 9 6"/>';
const ICON_REVERT = '<polyline points="1 4 1 10 7 10"/><path d="M3.51 15a9 9 0 1 0 2.13-9.36L1 10"/>';
/* ── Взаимодействие с бэкендом ──────────────────────────────────────── */
function errorMessage(err) {
    return err instanceof Error
        ? err.message
        : typeof err === "string"
            ? err
            : "неизвестная ошибка";
}
/**
 * Обновляет статусы твиков. Ошибка прав доступа здесь не фатальна:
 * карточки уже отрисованы, просто помечаем статусы как «по умолчанию».
 */
async function refreshStates() {
    try {
        const state = await invoke("get_applied_state");
        ui.states.clear();
        for (const item of state.items)
            ui.states.set(item.tweak_id, item.state);
    }
    catch (err) {
        ui.states.clear();
        setMessage(`Статусы недоступны: ${errorMessage(err)}`);
    }
    updateHeaderCounter();
    updateAdminStatus();
}
async function checkElevation() {
    try {
        ui.elevated = await invoke("is_elevated");
    }
    catch {
        // Мост недоступен — баннер не показываем, статус остаётся нейтральным.
        ui.elevated = null;
    }
    updateAdminStatus();
    updateElevationBanner();
}
async function loadStatusLine() {
    const [count, path] = await Promise.all([
        invoke("get_backup_count"),
        invoke("get_backup_path"),
    ]);
    const journal = document.getElementById("status-journal");
    if (journal) {
        journal.textContent = `Журнал: ${count} записей — ${path}`;
        journal.title = path;
    }
}
/* ── Телеметрия системы ─────────────────────────────────────────────── */
const STATS_INTERVAL_MS = 2000;
function setText(id, text) {
    const node = document.getElementById(id);
    if (node)
        node.textContent = text;
}
function setMeter(id, percent) {
    const bar = document.getElementById(id);
    if (bar)
        bar.style.width = `${Math.min(100, Math.max(0, percent))}%`;
}
async function refreshSystemStats() {
    try {
        const stats = await invoke("get_system_stats");
        setText("stats-cpu-value", `${stats.cpu_load_percent}%`);
        setMeter("stats-cpu-bar", stats.cpu_load_percent);
        setText("stats-cpu-name", stats.cpu_name);
        setText("stats-ram-value", `${stats.ram_load_percent}%`);
        setMeter("stats-ram-bar", stats.ram_load_percent);
        setText("stats-ram-sub", `Занято ${stats.ram_used_gb.toFixed(1)} ГБ из ${stats.ram_total_gb.toFixed(1)} ГБ`);
        setText("stats-gpu-name", stats.gpu_name);
        setText("stats-processes", String(stats.process_count));
        setText("stats-os-name", `${stats.os_name} (сборка ${stats.os_build})`);
    }
    catch {
        // Телеметрия необязательна: панель остаётся с прочерками.
    }
}
function startStatsPolling() {
    void refreshSystemStats();
    window.setInterval(() => void refreshSystemStats(), STATS_INTERVAL_MS);
}
/* ── Действия пользователя ──────────────────────────────────────────── */
async function applyOrRevert(tweak, apply) {
    if (ui.busy)
        return;
    ui.busy = true;
    setMessage(apply ? "Применение…" : "Откат…");
    try {
        const cmd = apply ? "apply_tweak" : "revert_tweak";
        await invoke(cmd, { tweakId: tweak.id });
        setMessage(apply ? `Применено: ${tweak.title}` : `Восстановлено: ${tweak.title}`);
    }
    catch (err) {
        // Например, отказ без прав администратора — показываем и продолжаем.
        showError(err);
    }
    finally {
        ui.busy = false;
    }
    await refreshStates();
    await loadStatusLine();
    rerenderVisible();
}
async function revertAll() {
    if (ui.busy)
        return;
    const confirmed = await confirmDialog("Откатить все настройки?", "Все параметры, которых касался TuneX, вернутся к состоянию из первой резервной копии.");
    if (!confirmed)
        return;
    ui.busy = true;
    setMessage("Полный откат…");
    try {
        const restored = await invoke("revert_all");
        setMessage(`Восстановлено записей: ${restored}`);
    }
    catch (err) {
        showError(err);
    }
    finally {
        ui.busy = false;
    }
    await refreshStates();
    await loadStatusLine();
    rerenderVisible();
}
function confirmDialog(title, text) {
    return new Promise((resolve) => {
        const dialog = el("dialog", "confirm");
        const body = el("div", "confirm__body");
        const heading = el("h3");
        heading.textContent = title;
        const paragraph = el("p");
        paragraph.textContent = text;
        const actions = el("div", "confirm__actions");
        const cancel = el("button", "btn btn--ghost");
        cancel.type = "button";
        cancel.textContent = "Отмена";
        const ok = el("button", "btn btn--danger");
        ok.type = "button";
        ok.textContent = "Подтвердить";
        actions.append(cancel, ok);
        body.append(heading, paragraph, actions);
        dialog.append(body);
        document.body.append(dialog);
        const close = (result) => {
            dialog.close();
            dialog.remove();
            resolve(result);
        };
        cancel.addEventListener("click", () => close(false));
        ok.addEventListener("click", () => close(true));
        dialog.addEventListener("cancel", () => close(false));
        dialog.addEventListener("click", (ev) => {
            if (ev.target === dialog)
                close(false);
        });
        dialog.showModal();
    });
}
/* ── Отрисовка карточек ─────────────────────────────────────────────── */
function registryLines(tweak) {
    const lines = [];
    for (const action of tweak.actions) {
        if (action.type === "registry") {
            const name = action.value_name === "" ? "(По умолчанию)" : action.value_name;
            lines.push(`${action.hive}\\${action.key_path} → ${name} = ${String(action.desired)}`);
        }
        else {
            lines.push(`Служба «${action.service_name}» → ${action.desired_start}`);
        }
    }
    return lines;
}
function buildRegistryDetails(tweak, backup) {
    const details = el("details", "details");
    const summary = el("summary");
    summary.append(svgIcon(ICON_CHEVRON));
    const summaryText = el("span");
    summaryText.textContent = "Показать ключ реестра";
    summary.append(summaryText);
    const body = el("div", "details__body");
    const pre = el("pre", "registry");
    for (const line of registryLines(tweak)) {
        const row = el("span", "registry__row");
        row.textContent = line;
        pre.append(row);
    }
    body.append(pre);
    const meta = el("p", "details__meta");
    const first = backup?.[0];
    meta.textContent = first
        ? `В backup.json сохранено исходное состояние (${first.created_at_utc}).`
        : "Резервная копия появится в backup.json при первом применении.";
    body.append(meta);
    for (const ref of tweak.references) {
        const link = el("a", "link");
        link.href = ref;
        link.target = "_blank";
        link.rel = "noopener";
        link.textContent = "Документация Microsoft Learn";
        body.append(link);
        break; // одна ссылка в карточке, полный список — в каталоге
    }
    details.append(summary, body);
    return details;
}
function buildCard(tweak) {
    const state = ui.states.get(tweak.id) ?? "default";
    const applied = state === "applied";
    const card = el("article", "card");
    card.dataset.tweakId = tweak.id;
    card.dataset.category = tweak.category;
    if (applied)
        card.classList.add("is-applied");
    const head = el("div", "card__head");
    const title = el("h3", "card__title");
    title.textContent = tweak.title;
    const badge = el("span", `badge badge--${tweak.risk}`);
    badge.textContent = RISK_LABELS[tweak.risk];
    badge.title = `Категория: ${CATEGORY_LABELS[tweak.category]}`;
    head.append(title, badge);
    card.append(head);
    const desc = el("p", "card__desc");
    desc.textContent = tweak.description;
    card.append(desc);
    card.append(buildRegistryDetails(tweak, null));
    const toggleRow = el("div", "card__toggle-row");
    const switchBox = el("span", "switch");
    const input = el("input", "switch__input");
    input.type = "checkbox";
    input.checked = applied;
    // Режим просмотра: переключатель заблокирован с понятной подсказкой.
    input.disabled = ui.busy || ui.elevated === false;
    if (input.disabled && ui.elevated === false) {
        input.title = "Требуются права администратора";
    }
    input.setAttribute("aria-label", tweak.title);
    const track = el("span", "switch__track");
    const knob = el("span", "switch__knob");
    switchBox.append(input, track, knob);
    const label = el("span", "card__toggle-label");
    label.textContent = STATE_LABELS[state];
    const revertBtn = el("button", "btn btn--ghost btn--danger");
    revertBtn.type = "button";
    revertBtn.append(svgIcon(ICON_REVERT));
    const revertText = el("span");
    revertText.textContent = "Откатить";
    revertBtn.append(revertText);
    revertBtn.disabled = state === "default" || ui.busy || ui.elevated === false;
    if (revertBtn.disabled && ui.elevated === false) {
        revertBtn.title = "Требуются права администратора";
    }
    input.addEventListener("change", () => {
        const next = input.checked;
        input.checked = !next; // вернём после ответа бэкенда
        void applyOrRevert(tweak, next);
    });
    revertBtn.addEventListener("click", () => {
        void applyOrRevert(tweak, false);
    });
    toggleRow.append(switchBox, label, revertBtn);
    card.append(toggleRow);
    // Ленивая загрузка снимка из журнала при первом раскрытии панели.
    const detailsNode = card.querySelector("details.details");
    detailsNode?.addEventListener("toggle", () => {
        if (!detailsNode.open || detailsNode.dataset.loaded === "1")
            return;
        detailsNode.dataset.loaded = "1";
        void invoke("get_tweak_backup", { tweakId: tweak.id })
            .then((backup) => {
            const fresh = buildRegistryDetails(tweak, backup);
            detailsNode.replaceWith(fresh);
            fresh.open = true;
        })
            .catch(() => {
            /* панель остаётся с путями из каталога */
        });
    });
    return card;
}
function matchesFilters(tweak) {
    if (ui.category !== "all" && tweak.category !== ui.category)
        return false;
    if (ui.query === "")
        return true;
    const haystack = [
        tweak.title,
        tweak.description,
        tweak.id,
        CATEGORY_LABELS[tweak.category],
        ...registryLines(tweak),
    ]
        .join("\n")
        .toLowerCase();
    return haystack.includes(ui.query);
}
function renderCards() {
    const host = document.getElementById("cards");
    if (!host)
        return;
    host.replaceChildren();
    const visible = ui.tweaks.filter(matchesFilters);
    if (visible.length === 0) {
        const empty = el("div", "empty");
        empty.textContent = "Ничего не найдено — измените запрос или категорию.";
        host.append(empty);
    }
    else {
        visible.forEach((tweak, index) => {
            const card = buildCard(tweak);
            // Каскадное появление: задержка растёт с номером карточки.
            card.style.setProperty("--enter-delay", `${Math.min(index * 45, 450)}ms`);
            host.append(card);
        });
    }
    updateHeaderCounter(visible.length);
}
function rerenderVisible() {
    renderCards();
}
function updateHeaderCounter(shown) {
    const counter = document.getElementById("view-counter");
    if (!counter)
        return;
    const appliedCount = [...ui.states.values()].filter((s) => s === "applied").length;
    const shownText = shown ?? ui.tweaks.length;
    counter.textContent = `Показано: ${shownText} из ${ui.tweaks.length} · применено: ${appliedCount}`;
}
function updateAdminStatus() {
    const status = document.getElementById("status-admin");
    if (!status)
        return;
    if (ui.elevated === false) {
        status.textContent = "Нет прав администратора — режим просмотра";
        status.className = "statusbar__item is-warn";
    }
    else if (ui.elevated === true) {
        status.textContent = "Права администратора: есть";
        status.className = "statusbar__item is-ok";
    }
    else {
        status.textContent = "Права администратора: уточняется…";
        status.className = "statusbar__item";
    }
}
function updateElevationBanner() {
    const banner = document.getElementById("elevation-banner");
    if (banner)
        banner.hidden = ui.elevated !== false;
}
function setMessage(text) {
    const node = document.getElementById("status-message");
    if (node)
        node.textContent = text;
}
function showError(err) {
    setMessage(`Ошибка: ${errorMessage(err)}`);
}
/** Каталог не загрузился — заменяем скелетоны понятным сообщением. */
function renderFatal(err) {
    const host = document.getElementById("cards");
    if (host) {
        host.replaceChildren();
        const empty = el("div", "empty");
        empty.textContent = `Не удалось загрузить каталог твиков: ${errorMessage(err)}`;
        host.append(empty);
    }
    showError(err);
}
/* ── Инициализация ──────────────────────────────────────────────────── */
function wireChrome() {
    document.querySelectorAll(".nav__item").forEach((btn) => {
        btn.addEventListener("click", () => {
            document.querySelectorAll(".nav__item").forEach((b) => b.classList.remove("is-active"));
            btn.classList.add("is-active");
            ui.category = (btn.dataset.category ?? "all");
            renderCards();
        });
    });
    const search = document.getElementById("search");
    search?.addEventListener("input", () => {
        ui.query = search.value.trim().toLowerCase();
        renderCards();
    });
    document.getElementById("revert-all")?.addEventListener("click", () => {
        void revertAll();
    });
}
async function bootstrap() {
    wireChrome();
    startStatsPolling();
    // Права проверяем параллельно: их результат влияет только на баннер
    // и строку статуса, загрузка каталога от него не зависит.
    void checkElevation();
    // Каталог и статусы загружаются независимо: карточки должны появиться,
    // даже если проверку статусов не удалось выполнить.
    try {
        ui.tweaks = await invoke("get_tweaks");
    }
    catch (err) {
        renderFatal(err);
        return;
    }
    renderCards();
    await refreshStates();
    await loadStatusLine();
}
void bootstrap();
