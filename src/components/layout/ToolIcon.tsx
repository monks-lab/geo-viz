import {
  Activity,
  BarChart2,
  Calculator,
  ChartColumn,
  Circle,
  CircleDashed,
  Cloud,
  Combine,
  Crosshair,
  Dices,
  Eye,
  FileSpreadsheet,
  Filter,
  Flame,
  Gem,
  GitCommitHorizontal,
  Globe,
  Grid3x3,
  Hexagon,
  Layers,
  Mountain,
  MoveUpRight,
  Radar,
  Route,
  ShieldCheck,
  Spline,
  Square,
  Sun,
  Table,
  Table2,
  Target,
  TrendingDown,
  TrendingUp,
  Waves,
} from "lucide-react";
import type { ToolIconName } from "@/lib/toolCatalog";

export function ToolIcon({ name, className = "h-3.5 w-3.5" }: { name: ToolIconName; className?: string }) {
  switch (name) {
    case "circle":
      return <Circle className={className} />;
    case "hexagon":
      return <Hexagon className={className} />;
    case "target":
      return <Target className={className} />;
    case "square":
      return <Square className={className} />;
    case "activity":
      return <Activity className={className} />;
    case "bar-chart-2":
      return <BarChart2 className={className} />;
    case "grid":
      return <Grid3x3 className={className} />;
    case "git-commit":
      return <GitCommitHorizontal className={className} />;
    case "filter":
      return <Filter className={className} />;
    case "dices":
      return <Dices className={className} />;
    case "layers":
      return <Layers className={className} />;
    case "combine":
      return <Combine className={className} />;
    case "table":
      return <Table className={className} />;
    case "file-spreadsheet":
      return <FileSpreadsheet className={className} />;
    case "shield-check":
      return <ShieldCheck className={className} />;
    case "crosshair":
      return <Crosshair className={className} />;
    case "move-up-right":
      return <MoveUpRight className={className} />;
    case "flame":
      return <Flame className={className} />;
    case "trending-up":
      return <TrendingUp className={className} />;
    case "cloud":
      return <Cloud className={className} />;
    case "gem":
      return <Gem className={className} />;
    case "route":
      return <Route className={className} />;
    case "circle-dashed":
      return <CircleDashed className={className} />;
    case "table-2":
      return <Table2 className={className} />;
    case "mountain":
      return <Mountain className={className} />;
    case "sun":
      return <Sun className={className} />;
    case "calculator":
      return <Calculator className={className} />;
    case "waves":
      return <Waves className={className} />;
    case "chart-column":
      return <ChartColumn className={className} />;
    case "eye":
      return <Eye className={className} />;
    case "spline":
      return <Spline className={className} />;
    case "globe":
      return <Globe className={className} />;
    case "radar":
      return <Radar className={className} />;
    case "trending-down":
      return <TrendingDown className={className} />;
  }
}
