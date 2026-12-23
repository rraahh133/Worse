import {AbsoluteFill, useCurrentFrame} from "remotion";
import {enter, tween} from "../motion";
import {Card, Headline, Icon} from "../parts/Ui";
import {useTheme} from "../theme";

const AGENTS = ["Claude Code", "Codex", "Antigravity", "Command Code", "DeepSeek", "Ollama"];
const FACTS = ["Prefers small commits", "Tests run per crate", "Use pnpm in the web app"];

export const Memory = () => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  return (
    <AbsoluteFill>
      <Headline title="One memory. Every agent." sub="What one agent learns, the next one already knows" />
      <svg width={1920} height={1080} style={{position: "absolute"}}>
        {AGENTS.map((agent, i) => {
          const angle = (i / AGENTS.length) * Math.PI * 2 + frame * 0.006;
          const x = 960 + Math.cos(angle) * 620;
          const y = 640 + Math.sin(angle) * 270;
          return (
            <g key={agent} opacity={tween(frame, 20 + i * 5, 18)}>
              <line x1={960} y1={640} x2={x} y2={y} stroke={theme.accent} strokeOpacity={0.35} strokeWidth={2} />
              <circle cx={960 + (x - 960) * ((frame / 45 + i / 6) % 1)} cy={640 + (y - 640) * ((frame / 45 + i / 6) % 1)} r={6} fill={theme.soft} />
            </g>
          );
        })}
      </svg>
      {AGENTS.map((agent, i) => {
        const angle = (i / AGENTS.length) * Math.PI * 2 + frame * 0.006;
        return (
          <Card key={agent} style={{left: 960 + Math.cos(angle) * 620 - 130, top: 640 + Math.sin(angle) * 270 - 36, width: 260, padding: "20px 0", textAlign: "center", fontSize: 26, ...enter(frame, 20 + i * 5)}}>
            {agent}
          </Card>
        );
      })}
      <Card style={{left: 700, top: 500, width: 520, height: 290, borderColor: `${theme.accent}99`, ...enter(frame, 12, 22, 30)}}>
        <div style={{display: "flex", alignItems: "center", gap: 14, padding: "26px 32px", fontSize: 30, fontWeight: 600}}>
          <Icon size={44} />
          Shared memory
        </div>
        {FACTS.map((fact, i) => (
          <div key={fact} style={{margin: "0 32px 12px", padding: "12px 18px", borderRadius: 12, background: "rgba(255,255,255,0.06)", fontSize: 21, ...enter(frame, 62 + i * 20)}}>
            {fact}
          </div>
        ))}
      </Card>
    </AbsoluteFill>
  );
};
