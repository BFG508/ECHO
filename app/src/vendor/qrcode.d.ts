// Types for the QR encoder that scripts/bundle-qrcode.mjs builds from app/vendor/QRCode.
import type { QrCodeConstructor } from '../ui/qr.js';

declare const EchoQRCode: QrCodeConstructor;
export default EchoQRCode;
