import { useStore } from '../store/useStore'

/** عربي / EN switch. */
export function LangToggle({ className = '' }: { className?: string }) {
  const lang = useStore((s) => s.lang)
  return (
    <button
      onClick={() => useStore.getState().setLang(lang === 'ar' ? 'en' : 'ar')}
      className={`font-bold transition active:scale-95 ${className}`}
      aria-label={lang === 'ar' ? 'Switch to English' : 'التبديل إلى العربية'}
    >
      {lang === 'ar' ? 'EN' : 'عربي'}
    </button>
  )
}
