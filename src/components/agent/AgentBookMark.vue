<template>
  <!-- 空会话的小插画，书页和书签沿用当前主题的强调色。 -->
  <svg class="book-mark" viewBox="0 0 92 68" fill="none" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <ellipse cx="46" cy="59" rx="32" ry="3.5" fill="currentColor" opacity=".09" />
    <g transform="rotate(-6 46 39)">
      <path d="M14 23Q31 20 45 28Q60 20 77 23L77 55Q58 52 48 59H43Q32 52 14 55Z" fill="currentColor" stroke="currentColor" stroke-width="3.5" />
      <path d="M16 20Q30 18 45 26Q59 18 75 20V52Q59 49 45 56Q30 49 16 52Z" fill="var(--qc-accent-soft)" stroke="currentColor" stroke-width="1.5" />
      <path d="M45 54Q33 46 19 48V17Q34 15 45 24Q57 16 72 17V48Q57 46 45 54Z" fill="var(--qc-bg-paper)" stroke="currentColor" stroke-width="1.8" />
      <path d="M45 25V53M24 25Q32 25 38 29M24 31Q32 31 38 35M24 37Q29 37 33 39M52 29Q57 26 65 25M52 35Q57 32 65 31" stroke="currentColor" stroke-width="1.6" opacity=".52" />
      <path d="M58 19L58 34L62 30L66 32V17.4Q62 17.6 58 19Z" fill="#dda75b" />
    </g>
    <path d="M36 3Q37.4 10 44 11Q37.4 12 36 19Q34.6 12 28 11Q34.6 10 36 3" fill="#dda75b" />
    <path d="M12 11L16 15M7 19L11 20M82 29V35M79 32H85" stroke="currentColor" stroke-width="2" opacity=".72" />
    <circle cx="55" cy="8" r="1.8" fill="currentColor" opacity=".55" />
  </svg>
</template>
<style scoped>
.book-mark { display: block; width: 76px; margin: 0 auto 15px; color: var(--qc-accent); }
@media (max-height: 520px) { .book-mark { display: none; } }
</style>
