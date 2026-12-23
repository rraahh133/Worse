import {AbsoluteFill, useCurrentFrame} from "remotion";
import {enter, tween} from "../motion";
import {Card, Headline} from "../parts/Ui";
import {MUTED, useTheme} from "../theme";

const AGENTS = [
  ["Claude Code", "Your Claude accounts, one after another"],
  ["Codex", "OpenAI's coding agent"],
  ["Antigravity", "Google's agent, with account swapping"],
  ["Command Code", "Adapter built in"],
  ["Any OpenAI-compatible API", "DeepSeek, OpenRouter, Ollama and more"],
];

export const Picker = () => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  const step = tween(frame, 56, 14) + tween(frame, 92, 14) + tween(frame, 128, 14);
  return (
    <AbsoluteFill>
      <Headline title="Every agent. One window." sub="Pick who answers, per session" />
      <Card style={{left: 560, top: 320, width: 800, height: 650, ...enter(frame, 14, 22, 60)}}>
        <div style={{position: "absolute", left: 18, right: 18, top: 20 + step * 122, height: 118, borderRadius: 16, background: `${theme.accent}22`, border: `1.5px solid ${theme.accent}88`}} />
        {AGENTS.map(([name, note], i) => (
          <div key={name} style={{position: "absolute", left: 48, right: 48, top: 40 + i * 122, ...enter(frame, 22 + i * 5)}}>
            <div style={{fontSize: 34, fontWeight: 600}}>{name}</div>
            <div style={{fontSize: 23, color: MUTED, marginTop: 8}}>{note}</div>
            <div style={{position: "absolute", right: 0, top: 18, fontSize: 36, color: theme.accent, opacity: Math.max(0, 1 - Math.abs(step - i) * 2)}}>✓</div>
          </div>
        ))}
      </Card>
    </AbsoluteFill>
  );
};
