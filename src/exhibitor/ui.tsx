import { useRef, type ReactNode } from 'react'

/** Small building blocks shared by the studio tabs. */

export function Section({ title, hint, children, right }: { title: string; hint?: ReactNode; children: ReactNode; right?: ReactNode }) {
  return (
    <section className="rounded-2xl bg-white p-4 ring-1 ring-black/5">
      <div className="mb-3 flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <h3 className="text-[15px] font-extrabold text-stone-900">{title}</h3>
          {hint && <p className="mt-0.5 text-sm leading-snug text-stone-500">{hint}</p>}
        </div>
        {right}
      </div>
      {children}
    </section>
  )
}

export function Field({ label, children, wide }: { label: string; children: ReactNode; wide?: boolean }) {
  return (
    <label className={`block ${wide ? 'col-span-2' : ''}`}>
      <span className="mb-1 block text-xs font-bold tracking-wide text-stone-500">{label}</span>
      {children}
    </label>
  )
}

export const inputCls =
  'h-11 w-full rounded-xl bg-stone-900/[0.04] px-3 text-[15px] font-semibold text-stone-900 ring-2 ring-transparent outline-none focus:bg-white focus:ring-brand'

/** A button that opens a file picker. */
export function FilePick({ accept, onFile, children, className = '', testId }: { accept: string; onFile: (f: File) => void; children: ReactNode; className?: string; testId?: string }) {
  const ref = useRef<HTMLInputElement>(null)
  return (
    <>
      <button type="button" onClick={() => ref.current?.click()} className={className}>
        {children}
      </button>
      <input
        ref={ref}
        type="file"
        accept={accept}
        hidden
        data-testid={testId}
        onChange={(e) => {
          const f = e.target.files?.[0]
          if (f) onFile(f)
          e.target.value = ''
        }}
      />
    </>
  )
}

export const kb = (n: number) => (n > 1024 * 1024 ? `${(n / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`)
