// The parts of the unit that nobody can touch yet: its body, and the sections still to come, with their lights off.
// Everything is drawn on a sheet of 1000 by 440; the controls on top use the same units.

const KNOBS = [[150, 'LOW'], [310, 'MID'], [468, 'HI']] as const
const MODES = [[186, 'ISOLATOR'], [232, 'CUT/ADD'], [346, 'TRANS/ROLL'], [392, 'GATE/DRIVE']] as const
const BUILD_UP = ['BPF ECHO', 'ECHO', 'NOISE', 'SPIRAL UP', 'REVERB UP']
const BREAK_DOWN = ['HPF ECHO', 'LPF ECHO', 'CRUSH ECHO', 'SPIRAL DOWN', 'REVERB DOWN']
const WHEEL = { x: 745, y: 195 }
const SLICE = 28

const round = (radius: number, degrees: number) => {
  const angle = (degrees - 90) * Math.PI / 180
  return `${WHEEL.x + radius * Math.cos(angle)} ${WHEEL.y + radius * Math.sin(angle)}`
}

function Lines({ x, y, text, gap = 9 }: { x: number; y: number; text: string; gap?: number }) {
  const lines = text.split(/ |(?<=\/)/)
  return <text x={x} y={y - ((lines.length - 1) * gap) / 2}>{lines.map((line, i) => <tspan key={line} x={x} dy={i && gap}>{line}</tspan>)}</text>
}

function Knob({ x, y, r, arc = 'none' }: { x: number; y: number; r: number; arc?: string }) {
  return (
    <g transform={`translate(${x} ${y})`}>
      <path d="M-32.5 32.5A46 46 0 1 1 32.5 32.5" transform={`scale(${r / 40})`} fill="none" stroke={arc} strokeWidth="1.6" />
      <ellipse cy={r * .16} rx={r * 1.06} ry={r * 1.04} fill="#000" opacity=".55" filter="url(#soft)" />
      <circle r={r} fill="url(#skirt)" />
      <circle r={r * .96} fill="none" stroke="#000" strokeWidth={r * .14} strokeDasharray={`${r * .05} ${r * .05}`} opacity=".55" />
      <circle r={r * .8} fill="url(#cap)" stroke="#000" strokeWidth=".8" />
      <path d={`M0 ${-r * .9}V${-r * .28}`} stroke="#c9c9c9" strokeWidth={r * .075} strokeLinecap="round" />
    </g>
  )
}

export function Body({ bank }: { bank: number }) {
  return (
    <svg className="body" viewBox="0 0 1000 440" role="img" aria-label="Scene FX, Isolate FX and Release FX are not built yet">
      <defs>
        <linearGradient id="shell" x2="0" y2="1"><stop stopColor="#17181a" /><stop offset=".5" stopColor="#2c2d30" /><stop offset="1" stopColor="#0c0c0d" /></linearGradient>
        <linearGradient id="tray" x2="0" y2="1"><stop stopColor="#28292c" /><stop offset=".45" stopColor="#3b3c40" /><stop offset="1" stopColor="#2e2f32" /></linearGradient>
        <linearGradient id="glass" x2="1" y2=".6"><stop stopColor="#fff" stopOpacity=".17" /><stop offset="1" stopColor="#fff" stopOpacity=".04" /></linearGradient>
        <linearGradient id="metal" x2="0" y2="1"><stop stopColor="#a9abae" /><stop offset=".12" stopColor="#7f8184" /><stop offset=".55" stopColor="#909295" /><stop offset="1" stopColor="#5b5d60" /></linearGradient>
        <linearGradient id="shine"><stop stopColor="#fff" stopOpacity="0" /><stop offset=".3" stopColor="#fff" stopOpacity=".2" /><stop offset=".55" stopColor="#000" stopOpacity=".12" /><stop offset=".8" stopColor="#fff" stopOpacity=".16" /><stop offset="1" stopColor="#000" stopOpacity=".15" /></linearGradient>
        <linearGradient id="chrome" x2="1" y2="1"><stop stopColor="#f2f3f4" /><stop offset=".22" stopColor="#77797c" /><stop offset=".45" stopColor="#d3d5d7" /><stop offset=".7" stopColor="#4c4e51" /><stop offset="1" stopColor="#c3c5c8" /></linearGradient>
        <linearGradient id="skirt" x2="0" y2="1"><stop stopColor="#4a4b4e" /><stop offset=".5" stopColor="#1b1c1d" /><stop offset="1" stopColor="#090909" /></linearGradient>
        <linearGradient id="cap" x2=".35" y2="1"><stop stopColor="#3b3c3f" /><stop offset=".5" stopColor="#1d1e20" /><stop offset="1" stopColor="#111213" /></linearGradient>
        <radialGradient id="disc"><stop offset=".55" stopColor="#1c1d1f" /><stop offset="1" stopColor="#0d0d0e" /></radialGradient>
        <pattern id="brushed" width="220" height="3" patternUnits="userSpaceOnUse"><path d="M0 .5H150M60 1.6H220M0 2.5H90" stroke="#fff" strokeWidth=".4" opacity=".16" /><path d="M30 1H200M0 2H120" stroke="#000" strokeWidth=".35" opacity=".2" /></pattern>
        <filter id="soft" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="4" /></filter>
        <clipPath id="face"><path d="M27 7H973Q984 7 986 18Q997 220 984 420Q982 432 970 432H30Q18 432 16 420Q3 220 14 18Q16 7 27 7Z" /></clipPath>
      </defs>
      <path d="M26 1H974Q989 1 991 17Q1003 220 990 422Q987 439 971 439H29Q13 439 10 422Q-3 220 9 17Q11 1 26 1Z" fill="url(#shell)" stroke="#000" />
      <g clipPath="url(#face)">
        <path d="M0 0H1000V440H0Z" fill="#060607" />
        <path d="M0 0H330L95 236H0Z" fill="url(#glass)" />
        <path d="M0 236H620L690 318H1000V440H0Z" fill="url(#tray)" />
        <path d="M0 236H620L690 318H1000" fill="none" stroke="#fff" opacity=".12" />
        <path d="M0 122H522L603 172Q611 179 603 186L522 236H0Z" fill="#000" transform="translate(0 4)" opacity=".6" filter="url(#soft)" />
        {['url(#metal)', 'url(#brushed)', 'url(#shine)'].map(fill => <path key={fill} d="M0 122H522L603 172Q611 179 603 186L522 236H0Z" fill={fill} />)}
        <path d="M0 122.7H522L603 172.6" fill="none" stroke="#fff" opacity=".5" />
        <path d="M0 146L22 154L84 172Q92 179 84 186L22 204L0 212Z" fill="#0a0a0b" />
      </g>

      <g className="print">
        <text x="46" y="182.500" fontSize="9">FX SOURCE</text>
        <text x="310" y="134" fill="#161617">ISOLATE FX</text>
        {KNOBS.map(([x, name]) => <g key={name}><Knob x={x} y={184} r={37} arc="#f4f4f4" /><text x={x + (name === 'HI' ? 60 : 64)} y="183" fontSize="13" fill="#161617">{name}</text></g>)}
      </g>
      <g className="print off amber">
        {[[20, 127, 'INPUT'], [20, 208, 'X-PAD']].map(([x, y, name]) => <g key={name}><rect x={x} y={y} width="50" height="23" rx="3" /><text x={+x + 25} y={+y + 15}>{name}</text></g>)}
        {MODES.map(([x, name]) => <g key={name}><rect x={x} y="127" width="42" height="23" rx="3" /><Lines x={x + 21} y={141.5} text={name} gap={8} /></g>)}
      </g>

      <circle cx={WHEEL.x} cy={WHEEL.y + 6} r="170" fill="#000" opacity=".7" filter="url(#soft)" />
      <circle cx={WHEEL.x} cy={WHEEL.y} r="168" fill="url(#chrome)" />
      <circle cx={WHEEL.x} cy={WHEEL.y} r="160" fill="#050505" />
      <circle cx={WHEEL.x} cy={WHEEL.y} r="157" fill="url(#disc)" />
      {[0, 180].flatMap(half => [-2.5, -1.5, -.5, .5, 1.5, 2.5].map(i => half + i * SLICE)).map(angle => (
        <path key={angle} d={`M${round(92, angle)}L${round(157, angle)}`} stroke="#000" strokeWidth="2.500" />
      ))}
      <g className="print off">
        {BUILD_UP.map((name, i) => <g key={name} className="red" transform={`rotate(${(i - 2) * SLICE} ${WHEEL.x} ${WHEEL.y})`}><Lines x={WHEEL.x} y={WHEEL.y - 121} text={name} gap={11} /></g>)}
        {BREAK_DOWN.map((name, i) => <g key={name} className="blue" transform={`rotate(${(2 - i) * SLICE} ${WHEEL.x} ${WHEEL.y})`}><Lines x={WHEEL.x} y={WHEEL.y + 128} text={name} gap={11} /></g>)}
      </g>
      <circle cx={WHEEL.x} cy={WHEEL.y} r="92" fill="#0a0a0b" stroke="#2c2d2f" />
      <circle cx={WHEEL.x} cy={WHEEL.y} r="62" fill="#131a24" stroke="#26364c" strokeWidth="3" />
      <Knob x={WHEEL.x} y={WHEEL.y} r={44} />
      <g className="print">
        <text x={WHEEL.x} y="19">SCENE FX</text>
        <text x={WHEEL.x} y={WHEEL.y - 73} fontSize="9">BUILD UP</text>
        <text x={WHEEL.x} y={WHEEL.y + 81} fontSize="9">BREAK DOWN</text>
        <text x="948" y="106">RELEASE FX</text>
        <rect x="926" y="113" width="44" height="17" rx="3" fill="#0b0b0c" stroke="#333" /><rect x="941" y="115" width="14" height="13" rx="2" fill="url(#skirt)" stroke="#000" />
        <text x="948" y="141" fontSize="7">BRAKE  ECHO  SPIN</text>
        <rect x="917" y="156" width="4" height="66" rx="1" fill="#4a1512" />
        <rect x="929" y="156" width="46" height="66" rx="5" fill="#050505" stroke="#2a2a2c" /><rect x="934" y="176" width="36" height="26" rx="6" fill="url(#skirt)" stroke="#000" /><path d="M938 180H966" stroke="#fff" opacity=".25" />
        <text x="978" y="288" fontSize="10" textAnchor="end">REMIX STATION</text>
        <text x="978" y="304" fontSize="14" textAnchor="end" fontWeight="600">rmx-net-link</text>
        <text x="610" y="350" fontSize="9">SUB 1</text><Knob x={610} y={385} r={22} />
        <text x="915" y="350" fontSize="9">SUB 2</text><Knob x={915} y={385} r={22} />
        <path d="M640 385H655L664 370M885 385H870L861 370" fill="none" stroke="#aaa" />

        <path d="M90 251H458" stroke="#8b8b8d" />
        <rect x="42" y="244" width="42" height="13" rx="2" fill="#dcdcdc" /><text x="63" y="254" fill="#161617" fontWeight="700" fontSize="9.500">BANK</text>
        {[1, 2, 3, 4].map(n => (
          <g key={n} className={n === bank ? 'bankmark on' : 'bankmark'}>
            <rect x={138 + 74 * n} y="243" width="22" height="15" rx="3" /><text x={149 + 74 * n} y="254">{n}</text>
          </g>
        ))}
        <text x="531" y="254" fontSize="9.500">OVERDUB</text>
        <text x="342" y="320">X-PAD FX</text>
        <path d="M480 370H502" stroke="#aaa" />
      </g>
    </svg>
  )
}
