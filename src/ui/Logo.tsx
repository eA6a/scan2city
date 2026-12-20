import { branding } from '../config/branding'

/** Exhibitor logo, or a built-in sun-over-palm mark tinted with the brand color. */
export function Logo({ size = 44, className = '' }: { size?: number; className?: string }) {
  if (branding.logo) {
    return (
      <img
        src={branding.logo}
        alt={branding.projectName}
        style={{ height: size, width: 'auto' }}
        className={`rounded-xl object-contain ${className}`}
      />
    )
  }
  return (
    <div
      className={`grid shrink-0 place-items-center rounded-xl bg-brand text-brand-ink shadow-[0_8px_20px_-8px_var(--brand)] ${className}`}
      style={{ width: size, height: size }}
      aria-label={branding.projectName}
    >
      <svg viewBox="0 0 32 32" width={size * 0.62} height={size * 0.62} fill="none" stroke="currentColor" strokeWidth={2.2} strokeLinecap="round">
        <path d="M7 21a9 9 0 0 1 18 0" opacity={0.55} />
        <path d="M4 25h24" />
        <path d="M16 25V14" />
        <path d="M16 14c-1.5-3-4.5-4-7.5-3.5M16 14c1.5-3 4.5-4 7.5-3.5M16 14c-.5-3 .5-5.5 2.5-7M16 14c-3-1-6 0-7.5 2.5M16 14c3-1 6 0 7.5 2.5" />
      </svg>
    </div>
  )
}
