/** The Hashtrust mark: yellow hash on midnight. */
export function Mark({ size = 22 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden="true">
      <rect width="32" height="32" fill="#160828" />
      <path
        d="M12.6 7.5l-2.2 17M21.6 7.5l-2.2 17M8.4 12.8h16.4M7.2 19.2h16.4"
        stroke="#fcff70"
        strokeWidth="2.6"
        strokeLinecap="square"
      />
    </svg>
  );
}
