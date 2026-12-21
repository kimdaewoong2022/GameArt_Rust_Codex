// Runs only inside the opt-in Rust test with a temporary app data directory.
window.addEventListener("DOMContentLoaded", async () => {
  const gpu = /*GPU*/false;
  const reference = "/*REFERENCE*/";
  const query = selector => document.querySelector(selector);
  const button = text => Array.from(document.querySelectorAll("button:enabled"))
    .find(el => el.textContent.includes(text));
  const wait = async (label, check, timeout = 12000) => {
    const deadline = performance.now() + timeout;
    while (performance.now() < deadline) {
      const value = check();
      if (value) return value;
      await new Promise(resolve => setTimeout(resolve, 30));
    }
    throw new Error("timeout " + label + " " + (query('[role=alert]')?.textContent ?? ""));
  };
  const click = async text => (await wait(text, () => button(text))).click();
  const fill = (element, text) => {
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(element), "value").set.call(element, text);
    element.dispatchEvent(new Event("input", { bubbles: true }));
  };
  try {
    fill(await wait("welcome", () => query(".project-form input")), "WebView 한글 시험");
    await click("프로젝트 만들기");
    await click("프로젝트 설정");
    await click("스타일 v2 저장");
    await click("프로젝트 설정");
    await click("스타일 이력");
    await wait("style history", () => query('[role=dialog] select')?.options.length === 2);
    query('[role=dialog] [aria-label=닫기]').click();
    await click("작업실");
    const fileInput = await wait("reference", () => query("#reference"));
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 512;
    const ctx = canvas.getContext("2d");
    ctx.fillStyle = "#e7be7f";
    ctx.fillRect(0, 0, 512, 512);
    ctx.fillStyle = "#315a56";
    ctx.fillRect(0, 320, 512, 192);
    const png = reference ? Uint8Array.from(atob(reference), c => c.charCodeAt(0))
      : await new Promise(resolve => canvas.toBlob(resolve, "image/png"));
    const files = new DataTransfer();
    files.items.add(new File([png], "참조 시험.png", { type: "image/png" }));
    fileInput.files = files.files;
    fileInput.dispatchEvent(new Event("change", { bubbles: true }));
    (await wait("rights", () => query('[role=dialog] input[type=checkbox]:enabled'))).click();
    await click("등록하고 사용");
    await wait("reference saved", () => query('[alt="선택한 참조 이미지"]')?.naturalWidth > 0);
    if (reference) {
      await click("실제 생성");
      fill(await wait("seed", () => query('input[inputmode="numeric"]')), "8302");
      (await wait("automatic ready", () => button("기준본 자동 제작"), 80000)).click();
      const jobs = () => Array.from(document.querySelectorAll(".job"));
      await wait("six queued", () => jobs().length >= 6);
      await wait("automatic checks", () => jobs().length >= 6 && jobs().every(el => {
        if (el.querySelector(".danger")) throw new Error("generation failed");
        const verdict = el.querySelector(".quality");
        return verdict && !verdict.textContent.includes("검사 대기");
      }), 300000);
      const count = jobs().length;
      const retries = jobs().filter(el => el.textContent.includes("재생성 등록")).length;
      const passed = jobs().filter(el => el.textContent.includes("기초 검사 통과")).length;
      const manual = jobs().filter(el => el.textContent.includes("수동 검수 필요")).length;
      if (passed + manual !== 6) throw new Error("missing final verdict");
      if (count !== 6 + retries || retries > 6) throw new Error("unexpected retry count");
      await click("이미지 검수");
      await wait("automatic gallery", () => document.querySelectorAll(".tile").length === count && query(".tile img")?.naturalWidth);
      const checkFilter = async (text, expected, verdict) => {
        const group = query('[aria-label="자동 검사 결과 필터"]');
        const chip = Array.from(group.querySelectorAll("button")).find(el => el.textContent === text + " " + expected);
        if (!chip) throw new Error("incorrect filter count " + text);
        chip.click();
        await wait(text, () => {
          const tiles = Array.from(document.querySelectorAll(".tile"));
          return chip.getAttribute("aria-pressed") === "true" && tiles.length === expected &&
            tiles.every(tile => tile.textContent.includes(verdict));
        });
      };
      await checkFilter("기초 검사 통과 · 미검수", passed, "기초 검사 통과");
      await checkFilter("수동 검수 필요", manual, "수동 검수 필요");
      await checkFilter("자동 재생성", retries, "재생성 · ");
      await checkFilter("전체", count, "");
      const sources = query('select[aria-label="기준본과 시작 시드"]');
      if (sources?.options.length !== 2 || !sources.options[1].textContent.includes("시드 8302")) {
        throw new Error("incorrect starting seed group");
      }
      sources.selectedIndex = 1;
      sources.dispatchEvent(new Event("change", { bubbles: true }));
      await wait("review reference", () => query('img[alt="검수 기준본"]')?.naturalWidth > 0);
      if (retries) {
        const hide = query(".review-source input[type=checkbox]");
        hide.click();
        await wait("hide originals", () => document.querySelectorAll(".tile").length === 6);
        await checkFilter("전체", 6, "");
        hide.click();
        await wait("show originals", () => document.querySelectorAll(".tile").length === count);
      }
      const guideCheck = async (view, shape, required) => {
        const tile = Array.from(document.querySelectorAll(".tile")).find(t => t.querySelector("strong")?.textContent.includes(view));
        if (!tile) throw new Error("missing " + view);
        tile.click();
        const image = await wait("output pixels", () => {
          const img = query('.output-frame img');
          return img?.naturalWidth && img;
        });
        const toggle = Array.from(document.querySelectorAll(".comparison label")).find(el => el.textContent.includes("범위 표시"));
        if (required && !toggle) throw new Error("missing guide " + view);
        if (toggle) {
          toggle.querySelector("input").click();
          await wait("output bounds", () => query(".output-guide " + shape));
          const svg = query(".output-guide");
          const box = svg.viewBox.baseVal;
          if (box.width !== image.naturalWidth || box.height !== image.naturalHeight) throw new Error("wrong guide resolution");
          const aligned = () => {
            const a = image.getBoundingClientRect(), b = svg.getBoundingClientRect();
            return a.width > 0 && a.height > 0 && ["x", "y", "width", "height"].every(k => Math.abs(a[k] - b[k]) < 1);
          };
          await wait("side-by-side guide", aligned);
          const overlay = await wait("overlay control", () => query(".comparison .row input[type=checkbox]:enabled"));
          overlay.click();
          await wait("layered guide", () => query(".sheet.layered") && aligned());
          const previous = image.getBoundingClientRect().height;
          fill(query('.comparison input[aria-label="확대"]'), "200");
          await wait("zoomed guide", () => image.getBoundingClientRect().height > previous * 1.9 && aligned());
        }
        query('.viewer [aria-label="닫기"]').click();
        await wait("viewer closed", () => !query(".viewer"));
      };
      await guideCheck("미소", "ellipse", true);
      await guideCheck("후면", "rect", false);
      const original = Array.from(document.querySelectorAll(".tile")).find(tile =>
        tile.textContent.includes("재생성 등록"));
      if (retries && !original) throw new Error("missing original");
      (original || query(".tile")).click();
      await wait("detail verdict", () => query(".viewer")?.textContent.includes("자동 검사 ·"));
      await wait("original PNG", () => query('img[alt="검수 이미지"]')?.naturalWidth > 0);
      if (retries) {
        const compare = query('select[aria-label="비교할 이미지"]');
        const pair = Array.from(compare.options).find(option => option.textContent.includes("자동 재생성 결과"));
        if (!pair) throw new Error("missing paired retry");
        compare.value = pair.value;
        compare.dispatchEvent(new Event("change", { bubbles: true }));
        await wait("regenerated PNG", () => query('img[alt="비교 이미지"]')?.naturalWidth > 0);
      }
      document.title = "QA:PASS automatic jobs=" + count + " retries=" + retries;
      return;
    }
    await click("표정 3종");
    const crop = await wait("portrait control", () => query(".portrait-frame input[type=checkbox]:enabled"));
    if (!crop.checked) crop.click();
    await wait("portrait preview", () => query(".portrait-preview svg[role=img]"));
    (await wait("mask option", () => query(".mask-option input:enabled"))).click();
    await wait("face bounds", () => query(".portrait-preview ellipse") && query(".mask-controls input"));
    await click("측면·후면만");
    await wait("preserve front", () => queryAllActive() === 2 && query(".turnaround-note input:checked"));
    await click("3면도 선택");
    await wait("rear view mirror", () => queryAllActive() === 3 && query(".turnaround-note input:checked") && !query(".portrait-preview"));
    for (const active of document.querySelectorAll(".choices button[aria-pressed=true]")) {
      active.click();
      await wait("clear preset", () => active.getAttribute("aria-pressed") === "false");
    }
    await click("기본");
    await wait("single reference", () => queryAllActive() === 1 && !query(".turnaround-note"));
    function queryAllActive() { return document.querySelectorAll(".choices button[aria-pressed=true]").length; }
    fill(query("#prompt"), "A silver lighthouse at dawn. Keep the horizon and colors, illustrated gouache.");
    if (gpu) {
      await click("실제 생성");
      (await wait("ready", () => button("참조 편집 요청"), 55000)).click();
      await wait("generation in progress", () => query(".content")?.textContent.includes("실행 중") ||
        query(".content")?.textContent.includes("서버 대기"), 30000);
    } else {
      await wait("disconnected diagnosis", () => query(".engine small.warn"), 55000);
      await click("시뮬레이션 시작");
    }
    const pause = await wait("queue", () => button("다음 작업부터 일시정지"));
    const before = performance.now();
    pause.click();
    await wait("pause", () => button("대기열 재개"));
    const latency = Math.round(performance.now() - before);
    if (latency > 1000) throw new Error("pause took " + latency + " ms");
    await click("대기열 재개");
    const state = gpu ? "생성 완료" : "시험 완료";
    await wait(state, () => query(".content")?.textContent.includes(state), 30000);
    if (gpu) {
      await click("이미지 검수");
      await wait("gallery", () => query(".tile img")?.naturalWidth > 0);
      const original = query(".tile img").src;
      query(".tile").click();
      (await wait("delete action", () => query('.viewer [data-action="trash"]'))).click();
      (await wait("confirm trash", () => query('.asset-confirm [data-action="confirm"]'))).click();
      const trash = await wait("moved to trash", () => !query(".viewer") && !query(".tile") &&
        query('[data-gallery="trash"]')?.textContent.includes("1") && query('[data-gallery="trash"]'));
      trash.click();
      await wait("trash preview", () => query(".in-trash .tile img")?.naturalWidth > 0);
      query(".in-trash .tile").click();
      const restore = await wait("read-only trash detail", () => query('.trash-detail [data-action="restore"]'));
      if (query(".trash-detail form")) throw new Error("editable trash");
      restore.click();
      (await wait("confirm restore", () => query('.asset-confirm [data-action="confirm"]'))).click();
      (await wait("trash cleared", () => !query(".viewer") && !query(".tile") &&
        query('[data-gallery="active"]')?.textContent.includes("1") && query('[data-gallery="active"]'))).click();
      await wait("restored original", () => query(".tile img")?.naturalWidth > 0 && query(".tile img").src === original);
    }
    await click("백업·복원");
    await click("현재 프로젝트 백업");
    await click("새 프로젝트로 복원");
    await wait("restore", () => query(".project-picker select")?.options.length === 2);
    document.title = "QA:PASS gpu=" + gpu + " pause_ms=" + latency;
  } catch (error) {
    document.title = "QA:FAIL " + String(error).slice(0, 400);
  }
}, { once: true });
