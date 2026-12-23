import {createContext, useContext} from "react";
import {loadFont as serifFont} from "@remotion/google-fonts/Newsreader";
import {loadFont as sansFont} from "@remotion/google-fonts/Inter";
import {loadFont as monoFont} from "@remotion/google-fonts/JetBrainsMono";

export const SERIF = serifFont("normal", {weights: ["400", "600"], subsets: ["latin"]}).fontFamily;
export const SANS = sansFont("normal", {weights: ["400", "500", "600"], subsets: ["latin"]}).fontFamily;
export const MONO = monoFont("normal", {weights: ["400", "500"], subsets: ["latin"]}).fontFamily;

export type ThemeName = "lime" | "blue";

export type Theme = {
  accent: string;
  soft: string;
  deep: [number, number, number];
  mid: [number, number, number];
  bright: [number, number, number];
};

export const THEMES: Record<ThemeName, Theme> = {
  lime: {accent: "#c8f04a", soft: "#eaffb0", deep: [6, 62, 48], mid: [28, 160, 92], bright: [200, 240, 74]},
  blue: {accent: "#3ea6ff", soft: "#cfe8ff", deep: [4, 16, 120], mid: [10, 60, 240], bright: [20, 225, 255]},
};

export const ThemeContext = createContext<Theme>(THEMES.lime);
export const useTheme = () => useContext(ThemeContext);

export const INK = "#f4f5f2";
export const MUTED = "#9a9fa6";
export const PANEL = "rgba(16,18,22,0.86)";
export const LINE = "rgba(255,255,255,0.11)";
