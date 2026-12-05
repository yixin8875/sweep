export function SweepMark({ className }: { className?: string }): JSX.Element {
  return (
    <svg
      className={className ? `sweep-mark ${className}` : 'sweep-mark'}
      viewBox="0 0 64 64"
      aria-hidden="true"
    >
      <g fill="none" stroke="#D99A33" strokeLinecap="round">
        <path d="M37 32c-6 5-12 10-20 16" strokeWidth="5" opacity="0.9" />
        <path d="M40 35c-5 5-10 9-16 14" strokeWidth="3" opacity="0.55" />
        <path d="M43 38c-4 4-8 7-12 11" strokeWidth="1.8" opacity="0.35" />
      </g>
      <path
        d="M43 10c1.6 9.6 6.2 14.2 15.8 15.8C49.2 27.4 44.6 32 43 41.6 41.4 32 36.8 27.4 27.2 25.8 36.8 24.2 41.4 19.6 43 10Z"
        fill="#111B2E"
      />
      <circle cx="18" cy="50" r="1.6" fill="#D99A33" opacity="0.5" />
      <circle cx="26" cy="54" r="1" fill="#D99A33" opacity="0.35" />
    </svg>
  )
}
