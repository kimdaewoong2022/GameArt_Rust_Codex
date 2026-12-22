// Runs only inside the opt-in Rust test with a temporary app data directory.
window.addEventListener("DOMContentLoaded", async () => {
  const gpu = /*GPU*/false;
  const ideas = /*IDEAS*/false;
  let ideaSeconds = "";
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
  let checked = 0;
  function checkLayout(el, label) {
    if (gpu || ideas) return;
    // A DOM click alone also works on controls hidden under a sticky panel.
    for (const panel of document.querySelectorAll(
      "html, .welcome-box, .project-form, .app, .sidebar, .content, .editor, .preview, " +
      ".prompt-editor, .prompt-controls, .prompt-output, .queue-pages, .job-row, .diagnostic"
    )) {
      if (panel.clientWidth && panel.scrollWidth > panel.clientWidth + 2) {
        throw new Error("horizontal overflow before " + label + " in " + (panel.className || panel.tagName));
      }
    }
    el.scrollIntoView({ block: "center", inline: "nearest" });
    const rect = el.getBoundingClientRect();
    const hit = document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2);
    if (!el.contains(hit)) throw new Error("unreachable button " + label);
    checked++;
  }
  const click = async text => {
    const el = await wait(text, () => button(text));
    checkLayout(el, text);
    el.click();
  };
  const fill = (element, text) => {
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(element), "value").set.call(element, text);
    element.dispatchEvent(new Event("input", { bubbles: true }));
  };
  try {
    fill(await wait("welcome", () => query(".project-form input")), "WebView 한글 시험");
    await click("프로젝트 만들기");
    await click("프로젝트 설정");
    let style = "";
    if (!gpu) {
      const field = await wait("project technique", () => query(".project-form select:enabled"));
      const gouache = Array.from(field.options).find(option => option.text === "과슈 일러스트");
      if (!gouache?.value) throw new Error("missing gouache preset");
      field.value = gouache.value;
      field.dispatchEvent(new Event("change", { bubbles: true }));
      style = "\nArt style: " + gouache.value;
    }
    await click("스타일 v2 저장");
    await click("프로젝트 설정");
    await click("스타일 이력");
    await wait("style history", () => query('[role=dialog] select')?.options.length === 2);
    query('[role=dialog] [aria-label=닫기]').click();
    await click("작업실");
    if (!gpu) {
      await click("자동 편집기");
      const editor = await wait("prompt editor", () => query('[role=dialog].prompt-editor'));
      if (editor.scrollWidth > editor.clientWidth + 2) throw new Error("prompt editor horizontal overflow");
      if (query("#pick-style") || !editor.querySelector(".prompt-reserved")?.textContent.includes("과슈 일러스트")) {
        throw new Error("project technique is not locked");
      }
      let selectedPrompt;
      if (ideas) {
        await click("로컬 LLM");
        const planner = () => query('.idea-panel select[aria-label="로컬 기획 모델"]:enabled');
        const model = await wait("local planner", () => planner()?.value);
        if (!["gameart-planner", "gameart-gpu-qwen3-4b"].includes(model)) throw new Error("test planner unavailable");
        const plannerGpu = model === "gameart-gpu-qwen3-4b";
        const count = plannerGpu ? 6 : 2;
        if (plannerGpu) {
          if (query(".idea-gpu input")?.checked !== false) throw new Error("cache clearing must require opt-in");
          const counts = await wait("candidate count controls", () => query('.idea-panel [aria-label="후보 수"]'));
          const six = Array.from(counts.querySelectorAll("button")).find(el => el.textContent.trim() === "6개");
          if (!six) throw new Error("missing six-candidate option");
          six.click();
          await wait("six candidates selected", () => six.getAttribute("aria-pressed") === "true");
        }
        fill(query('.idea-panel input[maxlength="150"]'), "구름을 수확하는 공중 농장 경영 게임");
        await click("캐릭터 후보 " + count + "개 받기");
        let previewed = 0;
        const choices = await wait("completed local concepts", () => {
          const problem = query(".idea-panel [role=alert]");
          if (problem) throw new Error("planner failed " + problem.textContent);
          // Progress can show partial batches while the model selector is still disabled.
          const options = Array.from(document.querySelectorAll(".idea-choice"));
          if (!planner()) {
            if (options.length && options.length < count) previewed = options.length;
            return;
          }
          if (!query(".idea-results small")?.textContent.includes("생성 시간")) return;
          return options.length >= count && options.every(choice => !choice.disabled) && options;
        }, 320000);
        if (choices.length !== count) throw new Error("incorrect number of local concepts");
        if (count > 2 && !previewed) throw new Error("missing early candidate batches");
        const titles = choices.map(choice => choice.querySelector("strong")?.textContent.trim());
        if (titles.some(title => !title) || new Set(titles).size !== count) throw new Error("empty or duplicate title");
        const elapsed = query(".idea-results small").textContent;
        ideaSeconds = " planner_gpu=" + plannerGpu + " candidates=" + count + " previewed=" + previewed + " " + elapsed;
        const index = plannerGpu ? count - 1 : 0;
        choices[index].click();
        await wait("chosen concept", () => query(".idea-selected strong")?.textContent.trim() === titles[index]);
        selectedPrompt = query(".prompt-text").textContent.trim();
        await click("직접 조합");
        await wait("editable model fields", () => query("#pick-role")?.selectedOptions[0]?.text.startsWith("✦"));
      }
      await click("프롬프트 적용");
      await wait("prompt applied", () => !editor.isConnected && query("#prompt")?.value.trim());
      const prompt = query("#prompt").value.trim();
      if (ideas && prompt !== selectedPrompt) throw new Error("selected concept changed on apply");
      if (!/[a-z]{3,}/i.test(prompt) || /[가-힣]/.test(prompt)) throw new Error("expected English prompt");
      // The editor supplies the subject. Rust adds the project technique once for both kinds.
      if (prompt.includes(style.trim())) throw new Error("style duplicated in editor");
      await wait("character style", () => query(".combo details p")?.textContent === prompt + style);
      await click("배경");
      await wait("background draft", () => query(".segmented.large [aria-pressed=true]")?.textContent === "배경");
      const place = "An empty harbor with a clear walking path.";
      fill(query("#prompt"), place);
      await wait("background style", () => query(".combo details p")?.textContent === place + style);
      await click("캐릭터");
      await wait("character draft restored", () => query("#prompt")?.value === prompt);
      fill(query("#prompt"), "");
      await wait("empty prompt", () => !query("#prompt").value && !query(".combo"));
    }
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
    if (!gpu) {
      await click("포즈 변경");
      await wait("dual reference preview", () => query(".identity-editor .portrait-preview svg") &&
        query(".combo details p")?.textContent.includes("Image 2 is a close-up"));
      await click("달리기");
      await wait("two poses", () => document.querySelectorAll(".combo").length === 2 &&
        Array.from(document.querySelectorAll(".combo details p")).every(p => p.textContent.endsWith(style)));
      await click("의상 변경");
      await wait("outfit region editor", () => query(".identity-editor .rear-patches"));
      fill(query("#prompt"), "Dress the character in a navy coat.");
      await wait("outfit preview", () => document.querySelectorAll(".combo").length === 1 &&
        query(".combo details p")?.textContent.includes("Change only the clothes."));
      await click("표정 변경");
      await wait("three expressions on the current outfit", () =>
        document.querySelectorAll(".combo").length === 3 &&
        Array.from(document.querySelectorAll(".combo details p")).every(p =>
          !p.textContent.includes("navy coat") && !p.textContent.includes("Image 2 is a close-up")));
      const panel = query(".identity-editor");
      if (panel.scrollWidth > panel.clientWidth + 2) throw new Error("identity editor horizontal overflow");
      await click("일반 편집");
      await wait("leave identity mode", () => !query(".identity-editor .portrait-preview"));
      fill(query("#prompt"), "");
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
      await click("저메모리");
      await wait("low memory profile", () => query(".memory-mode")?.textContent.includes("624×912"));
      fill(query('.generation-fields input[max="100"]'), "13");
      await click("13건 시뮬레이션 시작");
    }
    const pause = await wait("queue", () => button("다음 작업부터 일시정지"));
    checkLayout(pause, "일시정지");
    const before = performance.now();
    pause.click();
    await wait("pause", () => button("대기열 재개"));
    const latency = Math.round(performance.now() - before);
    if (latency > 1000) throw new Error("pause took " + latency + " ms");
    await click("대기열 재개");
    const state = gpu ? "생성 완료" : "시험 완료";
    await wait(state, () => query(".content")?.textContent.includes(state), 30000);
    if (!gpu) {
      await wait("all simulations", () => button("완료 13"), 30000);
      if (!query(".job")?.textContent.includes("저메모리")) throw new Error("lost job memory profile");
      const content = query(".content");
      const rows = () => document.querySelectorAll(".job").length;
      if (rows() !== 12) throw new Error("incorrect first page size");
      content.scrollTop = content.scrollHeight;
      const next = query('[aria-label="다음 페이지"]');
      if (next.getBoundingClientRect().top < 0) throw new Error("page controls scrolled out of view");
      next.click();
      await wait("last queue page", () => rows() === 1 && next.disabled && content.scrollTop === 0);
      await click("완료 13");
      await wait("filter resets queue page", () => rows() === 12 && query('[aria-label="이전 페이지"]').disabled);
      await click("환경 점검");
      await wait("offline hardware report", () => query(".devices")?.textContent.includes("로컬 RAM"));
      if (!query(".gpu-trials .primary:disabled") || !query(".devices")?.textContent.includes("시뮬레이션")) {
        throw new Error("offline diagnostics must leave real trials disabled");
      }
      if (query(".diagnostic").scrollWidth > query(".diagnostic").clientWidth + 2) {
        throw new Error("diagnostics horizontal overflow");
      }
      const devices = query(".devices");
      query('.diagnostic input[type="checkbox"]').click();
      document.querySelectorAll('.diagnostic input[type="checkbox"]')[1].click();
      await click("저장하고 다시 점검");
      await wait("dedicated settings rechecked", () => !devices.isConnected &&
        query(".devices")?.textContent.includes("전용 설정") && query(".gpu-trials .primary:disabled") &&
        query(".gpu-trials .tag")?.textContent.includes("저메모리"), 55000);
    }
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
    if (!gpu) {
      // The existing character has a subject reference, the background has none.
      // Adding one project image must keep those two draft roles distinct.
      await click("프로젝트 설정");
      const picker = await wait("style library", () => query('.project-form select[aria-label="기준 화풍 이미지"]'));
      picker.value = Array.from(picker.options).find(o => o.text.includes("참조 시험.png")).value;
      picker.dispatchEvent(new Event("change", { bubbles: true }));
      await wait("style thumbnail", () => query('.project-form img[alt="기준 화풍 이미지"]')?.naturalWidth > 0);
      await click("스타일 v3 저장");
      const styleLoaded = () => query('.style-reference img[alt="기준 화풍 이미지"]')?.naturalWidth > 0;
      const styled = n => {
        const text = query(".combo details p")?.textContent || "";
        return styleLoaded() && text.includes(n) && text.endsWith(style) && text.split("brushwork").length === 2;
      };
      await wait("style and subject", () => styled("Use Image 2 only") && query('[alt="선택한 참조 이미지"]')?.naturalWidth > 0);
      await click("배경");
      await wait("style only", () => styled("art style of Image 1") && !query('[alt="선택한 참조 이미지"]'));
      await click("프로젝트 설정");
      const second = await wait("second style input", () => query("#secondary-style-reference"));
      ctx.fillStyle = "#28664e";
      ctx.fillRect(0, 120, 512, 200);
      const secondFile = new DataTransfer();
      secondFile.items.add(new File([await new Promise(resolve => canvas.toBlob(resolve, "image/png"))],
        "배경 화풍 시험.png", {type: "image/png"}));
      second.files = secondFile.files;
      second.dispatchEvent(new Event("change", { bubbles: true }));
      (await wait("second rights", () => query('[role=dialog] input[type=checkbox]:enabled'))).click();
      await click("등록하고 사용");
      await wait("second style preview", () => query('.project-form img[alt="배경 화풍 이미지"]')?.naturalWidth > 0);
      await wait("new pair samples by default", () => query("#use-style-swatches")?.checked);
      query("#palette-correction").click();
      await wait("palette on", () => query("#palette-strength")?.value === "60");
      await click("스타일 v4 저장");
      const paired = start => {
        const text = query(".combo details p")?.textContent || "";
        return text.includes(`Images ${start} and ${start+1}`) && text.endsWith(style)
          && query(".style-swatch-status")
          && query(".palette-status")?.textContent.includes("60%")
          && query('.style-reference img[alt="캐릭터 화풍 이미지"]')?.naturalWidth > 0
          && query('.style-reference img[alt="배경 화풍 이미지"]')?.naturalWidth > 0;
      };
      await wait("two style sources on background", () => paired(1));
      await click("캐릭터");
      await wait("two style sources and a subject", () => paired(2));
    }
    await click("백업·복원");
    await click("현재 프로젝트 백업");
    await click("새 프로젝트로 복원");
    await wait("restore", () => query(".project-picker select")?.options.length === 2);
    document.title = "QA:PASS gpu=" + gpu + " ideas=" + ideas + " pause_ms=" + latency + ideaSeconds +
      " viewport=" + innerWidth + "x" + innerHeight + " dpr=" + devicePixelRatio + " buttons=" + checked;
  } catch (error) {
    document.title = "QA:FAIL " + String(error).slice(0, 400);
  }
}, { once: true });
