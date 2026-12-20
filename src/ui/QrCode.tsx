import QRCode from 'qrcode'
import { useEffect, useState } from 'react'
import { Logo } from './Logo'

/** Real, scannable QR code generated offline, with the brand mark in the middle. */
export function QrCode({ text, size = 148 }: { text: string; size?: number }) {
  const [src, setSrc] = useState<string | null>(null)
  useEffect(() => {
    let alive = true
    QRCode.toDataURL(text, { errorCorrectionLevel: 'H', margin: 0, width: size * 3, color: { dark: '#1c1917', light: '#ffffff' } })
      .then((url) => alive && setSrc(url))
      .catch(() => alive && setSrc(null))
    return () => {
      alive = false
    }
  }, [text, size])
  return (
    <div className="relative grid shrink-0 place-items-center rounded-2xl bg-white p-2.5 ring-1 ring-stone-900/10" style={{ width: size + 20, height: size + 20 }}>
      {src ? <img src={src} width={size} height={size} alt="Brochure QR code" className="[image-rendering:pixelated]" /> : <div style={{ width: size, height: size }} />}
      <div className="absolute rounded-xl bg-white p-1">
        <Logo size={Math.round(size * 0.22)} />
      </div>
    </div>
  )
}

export default QrCode
