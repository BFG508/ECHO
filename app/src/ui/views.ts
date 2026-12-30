import { ApiError, createEcho, revealEcho } from '../api/client.js';
import {
  accessTokenFor,
  decryptEcho,
  deriveEchoKeys,
  encodedPayloadByteLength,
  encryptEcho,
  formatShareFragment,
  MAX_FAILED_REVEALS,
  maxPlaintextBytes,
  minPassphraseCharacters,
  normalizePassphrase,
  parseShareFragment,
} from '../crypto/echoCrypto.js';
import type { CreateEchoResponse, RevealEchoResponse, ShareSecrets } from '../types/echo.js';
import { clear, copyText, element, setBusy } from './dom.js';
import { renderQr } from './qr.js';
import { startCountdown } from './time.js';
import { createTrace } from './trace.js';

const DEFAULT_EXPIRATION = 86400;
const EXPIRATIONS = new Map<number, string>([
  [300, '5 minutes'],
  [3600, '1 hour'],
  [86400, '1 day'],
  [604800, '7 days'],
]);

function statusBox(kind: 'error' | 'success' | 'info', message: string): HTMLDivElement {
  const box = element('div', `status status--${kind}`, message);
  box.setAttribute('role', kind === 'error' ? 'alert' : 'status');
  return box;
}

function readableError(error: unknown, withPassphrase = false): string {
  if (error instanceof ApiError) {
    if (error.status === 404 && withPassphrase) {
      return `The passphrase is wrong, or this echo has expired or has already been opened. After ${MAX_FAILED_REVEALS} wrong passphrases the server deletes it.`;
    }
    if (error.status === 404) return 'This echo does not exist, has expired, or has already been opened.';
    if (error.status === 429) return 'Too many requests came from your network. Wait a moment and try again.';
    return error.message;
  }
  if (error instanceof Error) return error.message;
  return 'ECHO could not finish this step. Reload the page and try again.';
}

function buildShareUrl(secrets: ShareSecrets): string {
  const url = new URL(window.location.href);
  url.search = '';
  url.hash = formatShareFragment(secrets).slice(1);
  return url.toString();
}

let renderGeneration = 0;

function nextGeneration(): number {
  renderGeneration += 1;
  return renderGeneration;
}

function focusView(root: HTMLElement): void {
  window.requestAnimationFrame(() => root.focus({ preventScroll: true }));
}

/** Adds a view to the page: its main column and the security notes beside it. */
function show(root: HTMLElement, main: HTMLElement): void {
  const view = element('div', 'view');
  view.append(main, securityNotes());
  root.append(view);
  focusView(root);
}

function returnToCreate(root: HTMLElement): void {
  history.replaceState(null, '', window.location.pathname + window.location.search);
  renderCreate(root);
}

/** A password input with a button that shows or hides what was typed. */
function passphraseField(id: string, labelText: string, detailText: string): { field: HTMLElement; input: HTMLInputElement } {
  const field = element('div', 'field');
  const head = element('div', 'field__head');
  const label = element('label', 'label', labelText);
  label.htmlFor = id;
  const toggle = element('button', 'link-button', 'Show');
  toggle.type = 'button';
  toggle.setAttribute('aria-controls', id);
  // The accessible name contains the visible word, so voice control finds it.
  toggle.setAttribute('aria-label', 'Show passphrase');
  const input = element('input', 'input');
  input.id = id;
  input.type = 'password';
  input.autocomplete = 'off';
  input.spellcheck = false;
  input.setAttribute('autocapitalize', 'off');
  input.setAttribute('autocorrect', 'off');
  const detail = element('small', 'field__detail', detailText);
  detail.id = `${id}-detail`;
  input.setAttribute('aria-describedby', detail.id);
  toggle.addEventListener('click', () => {
    const shown = input.type === 'password';
    input.type = shown ? 'text' : 'password';
    toggle.textContent = shown ? 'Hide' : 'Show';
    toggle.setAttribute('aria-label', shown ? 'Hide passphrase' : 'Show passphrase');
  });
  head.append(label, toggle);
  field.append(head, input, detail);
  return { field, input };
}

/** The time an echo has left, drawn and in words, followed by other facts about it. */
function lifetime(createdAt: number, expiresAt: number, facts: [string, string][]): HTMLElement {
  const section = element('div', 'lifetime');
  const trace = createTrace(expiresAt - createdAt);
  const list = element('dl', 'facts');
  const addFact = (term: string, text: string): HTMLElement => {
    const group = element('div');
    const value = element('dd', '', text);
    group.append(element('dt', '', term), value);
    list.append(group);
    return value;
  };
  startCountdown(addFact('Time left', ''), expiresAt, trace.update);
  for (const [term, text] of facts) addFact(term, text);
  section.append(trace.node, list);
  return section;
}

export function renderCreate(root: HTMLElement): void {
  const generation = nextGeneration();
  clear(root);

  const shell = element('section');
  const title = element('h1', 'title', 'Send a message that deletes itself');
  const intro = element(
    'p',
    'lead',
    'This browser encrypts the message and gives you a link. The server stores only the encrypted text and never receives the key.',
  );

  const form = element('form', 'form');
  const messageField = element('div', 'field');
  const messageHead = element('div', 'field__head');
  const label = element('label', 'label', 'Message');
  label.htmlFor = 'message';
  const meter = element('span', 'meter');
  const textarea = element('textarea', 'textarea');
  textarea.id = 'message';
  textarea.name = 'message';
  textarea.rows = 8;
  textarea.placeholder = 'Write or paste the message';
  textarea.required = true;
  textarea.autocomplete = 'off';
  textarea.spellcheck = false;
  messageHead.append(label, meter);
  messageField.append(messageHead, textarea);

  const expiryField = element('div', 'field');
  const expiryLabel = element('span', 'label', 'Expires after');
  expiryLabel.id = 'expiry-label';
  const choices = element('div', 'choices');
  choices.setAttribute('role', 'radiogroup');
  choices.setAttribute('aria-labelledby', expiryLabel.id);
  for (const [seconds, text] of EXPIRATIONS) {
    const choice = element('label', 'choice');
    const input = element('input');
    input.type = 'radio';
    input.name = 'expiry';
    input.value = String(seconds);
    input.checked = seconds === DEFAULT_EXPIRATION;
    choice.append(input, element('span', '', text));
    choices.append(choice);
  }
  expiryField.append(expiryLabel, choices);

  const burnLabel = element('label', 'check');
  const burn = element('input');
  burn.type = 'checkbox';
  burn.checked = true;
  burn.name = 'burn';
  const burnCopy = element('span', 'check__copy');
  const burnTitle = element('span', 'label', 'Burn after first reveal');
  burnTitle.id = 'burn-title';
  const burnDetail = element('small', '', 'The server deletes its copy the first time someone reveals the message.');
  burnDetail.id = 'burn-detail';
  burn.setAttribute('aria-labelledby', burnTitle.id);
  burn.setAttribute('aria-describedby', burnDetail.id);
  burnCopy.append(burnTitle, burnDetail);
  burnLabel.append(burn, burnCopy);

  const passphrase = passphraseField(
    'passphrase',
    'Passphrase (optional)',
    `Give it to the recipient another way, for example by phone. The link alone will not open the echo, and ${MAX_FAILED_REVEALS} wrong passphrases delete it. Use at least ${minPassphraseCharacters()} characters.`,
  );

  const submit = element('button', 'button button--primary', 'Create encrypted link');
  submit.type = 'submit';
  const status = element('div', 'status-slot');
  status.setAttribute('aria-live', 'polite');

  form.append(messageField, expiryField, burnLabel, passphrase.field, submit, status);
  shell.append(title, intro, form);
  show(root, shell);

  const updateMeter = (): void => {
    const bytes = textarea.value.length === 0 ? 0 : encodedPayloadByteLength(textarea.value);
    meter.textContent = `${bytes.toLocaleString('en')} of ${maxPlaintextBytes().toLocaleString('en')} bytes`;
    meter.classList.toggle('meter--over', bytes > maxPlaintextBytes());
  };
  updateMeter();
  textarea.addEventListener('input', updateMeter);

  form.addEventListener('submit', (event) => {
    event.preventDefault();
    if (submit.disabled) return;
    void (async () => {
      status.replaceChildren();
      const message = textarea.value;
      if (message.trim().length === 0) {
        status.append(statusBox('error', 'Write a message first.'));
        textarea.focus();
        return;
      }
      if (encodedPayloadByteLength(message) > maxPlaintextBytes()) {
        status.append(statusBox('error', 'The message is too long. Shorten it until the counter is within the limit.'));
        return;
      }

      const secret = passphrase.input.value;
      if (secret.length > 0) {
        try {
          normalizePassphrase(secret);
        } catch (error) {
          status.append(statusBox('error', readableError(error)));
          passphrase.input.focus();
          return;
        }
      }

      setBusy(submit, true, 'Encrypting…');
      try {
        const encrypted = await encryptEcho(message, secret.length > 0 ? secret : undefined);
        if (generation !== renderGeneration) return;
        const created = await createEcho({
          id: encrypted.secrets.id,
          ciphertext: encrypted.ciphertext,
          iv: encrypted.iv,
          accessTokenHash: encrypted.accessTokenHash,
          burnAfterReading: burn.checked,
          expiresInSeconds: Number(new FormData(form).get('expiry')),
          ...(encrypted.secrets.passphrase ? { maxFailedReveals: MAX_FAILED_REVEALS } : {}),
        });
        if (generation !== renderGeneration) return;

        textarea.value = '';
        passphrase.input.value = '';
        updateMeter();
        renderCreated(root, encrypted.secrets, burn.checked, created);
      } catch (error) {
        if (generation !== renderGeneration) return;
        status.append(statusBox('error', readableError(error)));
        setBusy(submit, false, '');
      }
    })();
  });
}

function renderCreated(
  root: HTMLElement,
  secrets: ShareSecrets,
  burn: boolean,
  created: CreateEchoResponse,
): void {
  const generation = nextGeneration();
  clear(root);
  const shell = element('section');
  shell.append(
    element('h1', 'title', 'Your echo is ready'),
    element('p', 'lead', [
      burn
        ? 'Send the whole link to one person.'
        : 'Everyone with the link can open it until it expires.',
      secrets.passphrase ? 'Give the passphrase another way, not next to the link.' : '',
      'Copy the link now, because ECHO cannot show it again.',
    ].filter((sentence) => sentence.length > 0).join(' ')),
    lifetime(created.createdAt, created.expiresAt, [
      ['Opens', burn ? 'Once' : 'Until it expires'],
      ['Key', '256 bits, only in the link'],
      ...(secrets.passphrase ? [['Passphrase', `Needed, ${MAX_FAILED_REVEALS} tries`] as [string, string]] : []),
    ]),
  );

  const url = buildShareUrl(secrets);
  const share = element('div', 'share');
  const input = element('input', 'share__input');
  input.value = url;
  input.readOnly = true;
  input.setAttribute('aria-label', 'Encrypted echo link');
  const copy = element('button', 'button button--primary', 'Copy link');
  copy.type = 'button';
  const feedback = element('div', 'status-slot');
  feedback.setAttribute('aria-live', 'polite');
  copy.addEventListener('click', () => {
    void (async () => {
      try {
        await copyText(url);
        if (generation !== renderGeneration) return;
        feedback.replaceChildren(statusBox('success', 'Link copied.'));
      } catch {
        if (generation !== renderGeneration) return;
        input.focus();
        input.select();
        feedback.replaceChildren(statusBox('info', 'The browser blocked the copy. The link is selected, so copy it with the keyboard or the menu.'));
      }
    })();
  });
  share.append(input, copy);

  const actions = element('div', 'actions');
  if (typeof navigator.share === 'function') {
    const nativeShare = element('button', 'button button--ghost', 'Share');
    nativeShare.type = 'button';
    nativeShare.addEventListener('click', () => {
      void navigator.share({ title: 'ECHO', text: 'Encrypted message', url }).catch(() => undefined);
    });
    actions.append(nativeShare);
  }

  const qrDetails = element('details', 'qr-details');
  const qrSummary = element('summary', '', 'Show QR code');
  const qrCopy = element('p', 'detail', 'This browser drew the code. The link was not sent anywhere to make it.');
  const canvas = element('canvas', 'qr');
  canvas.setAttribute('role', 'img');
  canvas.setAttribute('aria-label', 'QR code with the complete link');
  qrDetails.append(qrSummary, qrCopy, canvas);
  renderQr(canvas, url).catch(() => {
    if (generation !== renderGeneration) return;
    qrDetails.replaceChildren(
      qrSummary,
      statusBox('info', 'This browser could not draw the QR code. Copy the link instead.'),
    );
  });

  const another = element('button', 'button button--ghost', 'Create another echo');
  another.type = 'button';
  another.addEventListener('click', () => returnToCreate(root));
  actions.append(another);

  const stack = element('div', 'stack');
  stack.append(share, feedback, qrDetails, actions);
  shell.append(stack);
  show(root, shell);
}

export function renderOpen(root: HTMLElement): void {
  const generation = nextGeneration();
  clear(root);
  const secrets = parseShareFragment(window.location.hash);
  const shell = element('section');

  if (secrets === null) {
    shell.append(
      element('h1', 'title', 'This echo link is malformed'),
      element('p', 'lead', 'Part of it is missing or changed. Copy the whole link again, including everything after the # sign.'),
    );
    const home = element('button', 'button button--primary', 'Create a new echo');
    home.type = 'button';
    home.addEventListener('click', () => returnToCreate(root));
    shell.append(home);
    show(root, shell);
    return;
  }

  shell.append(
    element('h1', 'title', 'Someone sent you an echo'),
    element('p', 'lead', 'Nothing has been downloaded yet. If the echo opens only once, revealing it deletes it from the server, so wait until you can read it.'),
  );

  const form = element('form', 'form');
  const passphrase = secrets.passphrase
    ? passphraseField(
      'passphrase',
      'Passphrase',
      `The sender should give it to you another way. After ${MAX_FAILED_REVEALS} wrong passphrases the server deletes the echo.`,
    )
    : null;
  const reveal = element('button', 'button button--primary button--wide', 'Reveal echo');
  reveal.type = 'submit';
  const status = element('div', 'status-slot');
  status.setAttribute('aria-live', 'polite');
  const stack = element('div', 'actions');
  stack.append(reveal, status);
  if (passphrase !== null) {
    passphrase.input.required = true;
    form.append(passphrase.field);
  }
  form.append(stack);
  shell.append(form);
  show(root, shell);

  form.addEventListener('submit', (event) => {
    event.preventDefault();
    if (reveal.disabled) return;
    void (async () => {
      status.replaceChildren();
      const secret = passphrase?.input.value;
      if (passphrase !== null && secret !== undefined) {
        try {
          normalizePassphrase(secret);
        } catch (error) {
          status.append(statusBox('error', readableError(error)));
          passphrase.input.focus();
          return;
        }
      }
      setBusy(reveal, true, 'Revealing…');
      try {
        const keys = await deriveEchoKeys(secrets, secret);
        if (generation !== renderGeneration) return;
        const payload = await revealEcho(secrets.id, accessTokenFor(keys));
        if (generation !== renderGeneration) return;
        const message = await decryptEcho(keys, payload.iv, payload.ciphertext);
        if (generation !== renderGeneration) return;
        history.replaceState(null, '', window.location.pathname + window.location.search);
        renderMessage(root, message, payload);
      } catch (error) {
        if (generation !== renderGeneration) return;
        status.append(statusBox('error', readableError(error, passphrase !== null)));
        setBusy(reveal, false, '');
        if (passphrase !== null) {
          passphrase.input.value = '';
          passphrase.input.focus();
        }
      }
    })();
  });
}

function renderMessage(root: HTMLElement, message: string, payload: RevealEchoResponse): void {
  const generation = nextGeneration();
  clear(root);
  const shell = element('section');
  shell.append(element('h1', 'title', 'The echo says'));
  const messageBox = element('pre', 'message');
  messageBox.textContent = message;

  const buttons = element('div', 'actions');
  const copy = element('button', 'button button--primary', 'Copy message');
  copy.type = 'button';
  const copyStatus = element('div', 'status-slot');
  copyStatus.setAttribute('aria-live', 'polite');
  copy.addEventListener('click', () => {
    void (async () => {
      try {
        await copyText(message);
        if (generation !== renderGeneration) return;
        copyStatus.replaceChildren(statusBox('success', 'Message copied. Your clipboard history may keep it.'));
      } catch {
        if (generation !== renderGeneration) return;
        copyStatus.replaceChildren(statusBox('info', 'The browser blocked the copy. Select the message and copy it yourself.'));
      }
    })();
  });
  const home = element('button', 'button button--ghost', 'Create your own echo');
  home.type = 'button';
  home.addEventListener('click', () => renderCreate(root));
  buttons.append(copy, home);

  const stack = element('div', 'stack');
  stack.append(
    payload.burnAfterReading
      ? element('p', 'detail', 'The server deleted its copy. If you close or reload this page, the message is gone.')
      : lifetime(payload.createdAt, payload.expiresAt, [['Opens', 'Until it expires']]),
    buttons,
    copyStatus,
  );
  shell.append(messageBox, stack);
  show(root, shell);
}

function securityNotes(): HTMLElement {
  const notes = element('aside', 'notes');
  notes.append(
    element('h2', 'notes__title', 'What ECHO cannot protect'),
    element('p', '', 'Anyone with the complete link can read the message, unless it also needs a passphrase. The key is the part after the # sign.'),
    element('p', '', 'A compromised device, a browser extension, a screenshot or a clipboard history can expose the text.'),
    element('p', '', 'The server also delivers this page. Use an ECHO server that you trust, over HTTPS.'),
  );
  return notes;
}
