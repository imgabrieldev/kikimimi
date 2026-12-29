/**
 * A stand-in for Meet's page, with the structure the reader depends on and nothing of its looks.
 *
 * The structure is what meeting-assistant measured on real calls: the names of the icons, the tiles, the
 * region of the captions and its furniture, the dialog with their switch. The settings are what the source of
 * attendee, a bot, clicks through. It is a model. Only a real call proves that Meet still looks like it.
 */

export type Language = "en" | "pt";

const WORDS = {
  en: {
    you: "You",
    captions: "Captions",
    account: "Google Account",
    pin: (name: string) => `Pin ${name} to your main screen`,
    bottom: "Jump to bottom",
    toggle: "Turn on captions",
    leave: "Leave call",
    settings: "Settings",
  },
  pt: {
    you: "Você",
    captions: "Legendas",
    account: "Conta do Google",
    pin: (name: string) => `Fixar ${name} na tela principal`,
    bottom: "Ir para o final",
    toggle: "Ativar legendas",
    leave: "Sair da chamada",
    settings: "Configurações",
  },
};

export interface MeetOptions {
  language?: Language;
  /** `switch` is the older toolbar, `dialog` the newer one. */
  toolbar?: "switch" | "dialog";
  /** Whether Meet's class names are the ones known. They change with its builds. */
  knownClasses?: boolean;
  captionsOn?: boolean;
  dialogDelay?: number;
  /** The language the captions listen for when the call starts. */
  spoken?: string;
  /** Whether the menu and the tabs of the settings have the icons expected of them, or only words. */
  settingsIcons?: boolean;
  /** Whether the list of languages waits for its tab to be opened. */
  lazyTab?: boolean;
  /** Whose session it is. */
  me?: string;
  address?: string;
}

export interface Person {
  id: string;
  name: string;
  /** Where their picture is, for who has one. */
  portrait?: string;
}

export class FakeMeet {
  readonly me: Person;
  readonly words: (typeof WORDS)[Language];
  captionsOn: boolean;
  menuPresses = 0;
  togglePresses = 0;
  settingsOpened = 0;
  spoken: string;
  translatedTo = "";
  readonly #document: Document;
  readonly #options: Required<MeetOptions>;
  readonly #toolbar: HTMLElement;
  readonly #tiles: HTMLElement;
  readonly #rows = new Map<string, HTMLElement>();
  #region: HTMLElement | null = null;
  #list: HTMLElement | null = null;

  constructor(document: Document, options: MeetOptions = {}) {
    this.#document = document;
    this.#options = {
      language: "en",
      toolbar: "dialog",
      knownClasses: false,
      captionsOn: false,
      dialogDelay: 0,
      spoken: "en-US",
      settingsIcons: true,
      lazyTab: false,
      me: "Davi Melo",
      address: "davi@example.com",
      ...options,
    };
    this.words = WORDS[this.#options.language];
    this.me = { id: "spaces/sim/devices/1", name: this.#options.me };
    this.captionsOn = this.#options.captionsOn;
    this.spoken = this.#options.spoken;
    document.documentElement.lang = this.#options.language;
    const account = this.#el("a", { "aria-label": `${this.words.account}: ${this.me.name} \n(${this.#options.address})` });
    this.#tiles = this.#el("main");
    this.#toolbar = this.#el("div", { "data-sim": "toolbar" });
    document.body.append(account, this.#tiles);
  }

  /** The page before joining: a preview of oneself and a button to leave, and nothing about captions. */
  lobby(): void {
    this.addPerson(this.me);
    this.#toolbar.replaceChildren(this.#microphone(), this.#iconButton("call_end", { "aria-label": this.words.leave }));
    this.#document.body.append(this.#toolbar);
  }

  join(): void {
    if (this.#toolbar.childElementCount === 0) this.lobby();
    this.#toolbar.append(this.#options.toolbar === "dialog" ? this.#captionsMenu() : this.#captionsToggle());
    this.#toolbar.append(this.#moreOptions());
    if (this.captionsOn) this.#showCaptions();
  }

  /** Meet keeps the address and takes everything away. */
  leave(): void {
    this.#toolbar.remove();
    this.#tiles.replaceChildren();
    this.#hideCaptions();
    this.#document.querySelectorAll('[role="dialog"], [role="menu"]').forEach((open) => open.remove());
  }

  /** The mouse rests, and the toolbar leaves the page. */
  setToolbar(shown: boolean): void {
    if (shown) this.#document.body.append(this.#toolbar);
    else this.#toolbar.remove();
  }

  addPerson(person: Person, stream: MediaStream | null = null): void {
    const tile = this.#el("div", { "data-participant-id": person.id, style: "position: relative; width: 320px; height: 240px" });
    const pin = this.#el("button");
    pin.append(this.#el("span", {}, this.words.pin(person.name)));
    const video = this.#el("video", { autoplay: "", playsinline: "" }) as HTMLVideoElement;
    // Never by its own sound: the call's sound has players of its own.
    video.muted = true;
    if (stream !== null) video.srcObject = stream;
    const place = "position: absolute; left: 120px; top: 80px; width: 80px; height: 80px";
    if (person.portrait) tile.append(this.#el("img", { src: person.portrait, style: place }));
    const shown = person.id === this.me.id ? this.words.you : person.name;
    // Every tile has a menu of its own, with the icon of the call's.
    tile.append(this.#iconButton("more_vert"), pin, video, this.#icon("keep"), this.#el("span", {}, shown), this.#el("div"));
    this.#tiles.append(tile);
  }

  removePerson(id: string): void {
    this.#tile(id)?.remove();
  }

  /** Meet gives a picture's seat to somebody else. */
  setPicture(id: string, stream: MediaStream | null): void {
    const video = this.#tile(id)?.querySelector("video");
    if (video) video.srcObject = stream;
  }

  setMuted(muted: boolean): void {
    const button = this.#toolbar.querySelector('[data-sim="microphone"]')!;
    button.setAttribute("data-is-muted", String(muted));
    button.querySelector("i")!.textContent = muted ? "mic_off" : "mic";
  }

  /** One row holds a person's stretch of talking, and its words are rewritten in place. */
  say(person: Person, text: string, row = person.id): void {
    if (this.#list === null) return;
    const shown = person.id === this.me.id ? this.words.you : person.name;
    let element = this.#rows.get(row);
    if (element === undefined) {
      element = this.#row(shown);
      this.#rows.set(row, element);
      this.#list.insertBefore(element, this.#list.querySelector('[data-sim="furniture"]'));
    }
    (element.querySelector('[data-sim="words"]')!.firstChild as Text).data = text;
  }

  dropRow(row: string): void {
    this.#rows.get(row)?.remove();
    this.#rows.delete(row);
  }

  /** Meet draws every row again, as new elements. */
  redraw(): void {
    for (const [row, old] of this.#rows) {
      const fresh = old.cloneNode(true) as HTMLElement;
      old.replaceWith(fresh);
      this.#rows.set(row, fresh);
    }
  }

  get region(): HTMLElement | null {
    return this.#region;
  }

  #row(speaker: string): HTMLElement {
    const known = this.#options.knownClasses;
    const row = this.#el("div", known ? { class: "nMcdL" } : {});
    const head = this.#el("div");
    const name = this.#el("div");
    name.append(this.#el("span", known ? { class: "NWpY1d" } : {}, speaker));
    head.append(this.#el("img"), name);
    const words = this.#el("div", { "data-sim": "words", ...(known ? { class: "ygicle" } : {}) }, " ");
    row.append(head, words);
    return row;
  }

  #setCaptions(on: boolean): void {
    this.captionsOn = on;
    if (on) this.#showCaptions();
    else this.#hideCaptions();
  }

  #showCaptions(): void {
    const region = this.#el("div", { role: "region", tabindex: "0", "aria-label": this.words.captions });
    const list = this.#el("div");
    const furniture = this.#el("div", { "data-sim": "furniture" });
    const bottom = this.#iconButton("arrow_downward");
    bottom.append(this.#el("span", {}, this.words.bottom));
    furniture.append(bottom);
    list.append(furniture, this.#el("div", { "data-sim": "furniture" }));
    region.append(list);
    this.#document.body.append(region);
    this.#region = region;
    this.#list = list;
  }

  #hideCaptions(): void {
    this.#region?.remove();
    this.#region = null;
    this.#list = null;
    this.#rows.clear();
  }

  #microphone(): HTMLElement {
    const wrap = this.#el("div");
    const camera = this.#iconButton("videocam", { "data-is-muted": "true" });
    wrap.append(camera, this.#iconButton("mic", { "data-is-muted": "false", "data-sim": "microphone" }));
    return wrap;
  }

  #captionsToggle(): HTMLElement {
    const button = this.#iconButton(this.captionsOn ? "closed_caption" : "closed_caption_off");
    button.addEventListener("click", () => {
      this.togglePresses += 1;
      this.#setCaptions(!this.captionsOn);
      button.querySelector("i")!.textContent = this.captionsOn ? "closed_caption" : "closed_caption_off";
    });
    return button;
  }

  #captionsMenu(): HTMLElement {
    const menu = this.#iconButton("translate_cc", {
      "data-sim": "captions-menu",
      "aria-haspopup": "dialog",
      "aria-expanded": "false",
      "aria-pressed": String(this.captionsOn),
    });
    menu.addEventListener("click", () => {
      this.menuPresses += 1;
      const open = this.#document.querySelector('[role="dialog"]');
      open?.remove();
      menu.setAttribute("aria-expanded", String(open === null));
      if (open !== null) return;
      if (this.#options.dialogDelay === 0) this.#openDialog(menu);
      else setTimeout(() => this.#openDialog(menu), this.#options.dialogDelay);
    });
    return menu;
  }

  #openDialog(menu: HTMLElement): void {
    if (menu.getAttribute("aria-expanded") !== "true") return;
    const dialog = this.#el("div", { role: "dialog" });
    const toggle = this.#iconButton(this.captionsOn ? "check" : "closed_caption_off", { "data-sim": "captions-toggle" });
    toggle.append(this.words.toggle);
    toggle.addEventListener("click", () => {
      this.togglePresses += 1;
      this.#setCaptions(!this.captionsOn);
      menu.setAttribute("aria-pressed", String(this.captionsOn));
      toggle.querySelector("i")!.textContent = this.captionsOn ? "check" : "closed_caption_off";
    });
    dialog.append(toggle);
    this.#document.body.append(dialog);
  }

  #moreOptions(): HTMLElement {
    const more = this.#iconButton("more_vert", { "aria-expanded": "false" });
    more.addEventListener("click", () => {
      const open = this.#document.querySelector('[role="menu"]');
      more.setAttribute("aria-expanded", String(open === null));
      if (open !== null) return open.remove();
      const menu = this.#el("ul", { role: "menu" });
      const other = this.#menuItem("fullscreen", "Full screen");
      const settings = this.#menuItem("settings", this.words.settings);
      settings.addEventListener("click", () => {
        more.click();
        this.settingsOpened += 1;
        setTimeout(() => this.#openSettings(), this.#options.dialogDelay);
      });
      menu.append(other, settings);
      this.#document.body.append(menu);
    });
    return more;
  }

  #menuItem(icon: string, words: string): HTMLElement {
    const item = this.#el("li", { role: "menuitem" });
    item.append(this.#icon(this.#options.settingsIcons ? icon : "unheard_of"), this.#el("span", {}, words));
    return item;
  }

  /** The list of languages to translate into comes first here, so that taking the first one is wrong. */
  #openSettings(): void {
    const dialog = this.#el("div", { role: "dialog" });
    const closing = this.#iconButton("close");
    closing.addEventListener("click", () => dialog.remove());
    const tab = this.#el("button", { role: "tab", "aria-label": this.words.captions });
    if (this.#options.settingsIcons) tab.append(this.#icon("closed_caption"));
    const show = () => {
      if (dialog.querySelector("ul") !== null) return;
      const into = this.#languages(["en", "pt-BR", "es"], () => this.translatedTo, (code) => (this.translatedTo = code));
      const spoken = ["en-US", "en-GB", "pt-BR", "pt-PT", "es-ES"];
      dialog.append(into, this.#languages(spoken, () => this.spoken, (code) => (this.spoken = code)));
    };
    tab.addEventListener("click", show);
    dialog.append(closing, tab);
    if (!this.#options.lazyTab) show();
    this.#document.body.append(dialog);
    closing.focus();
  }

  #languages(codes: string[], chosen: () => string, choose: (code: string) => void): HTMLElement {
    const list = this.#el("ul", { role: "listbox" });
    const mark = () => {
      for (const option of list.children)
        option.setAttribute("aria-selected", String(option.getAttribute("data-value") === chosen()));
    };
    for (const code of codes) {
      const option = this.#el("li", { role: "option", "data-value": code }, code);
      option.addEventListener("click", () => (choose(code), mark()));
      list.append(option);
    }
    mark();
    return list;
  }

  #tile(id: string): Element | null {
    return this.#tiles.querySelector(`[data-participant-id="${id}"]`);
  }

  #iconButton(icon: string, attributes: Record<string, string> = {}): HTMLElement {
    const button = this.#el("button", attributes);
    button.append(this.#icon(icon));
    return button;
  }

  #icon(name: string): HTMLElement {
    return this.#el("i", { class: "google-symbols" }, name);
  }

  #el(tag: string, attributes: Record<string, string> = {}, text?: string): HTMLElement {
    const element = this.#document.createElement(tag);
    for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
    if (text !== undefined) element.append(text);
    return element;
  }
}
