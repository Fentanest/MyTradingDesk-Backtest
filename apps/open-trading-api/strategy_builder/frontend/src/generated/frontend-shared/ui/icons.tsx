/**
 * 공용 Lucide 아이콘 경계.
 *
 * 앱은 `lucide-react`를 직접 import하지 않는다. 이 파일에서 기본 크기 20px와
 * stroke 1.75를 한 번 정하고, 문맥상 필요한 경우에만 16/20/24px 중 하나를
 * `size`나 클래스 이름으로 명시한다. 새 아이콘도 반드시 이 경계를 통해 추가한다.
 */
import { forwardRef, type ForwardRefExoticComponent, type RefAttributes } from "react";
import {
  Activity as ActivityGlyph,
  AlertCircle as AlertCircleGlyph,
  AlertTriangle as AlertTriangleGlyph,
  Archive as ArchiveGlyph,
  ArrowDown as ArrowDownGlyph,
  ArrowLeft as ArrowLeftGlyph,
  ArrowRight as ArrowRightGlyph,
  ArrowUp as ArrowUpGlyph,
  BarChart3 as BarChart3Glyph,
  Bell as BellGlyph,
  BellOff as BellOffGlyph,
  BellRing as BellRingGlyph,
  Bot as BotGlyph,
  Calendar as CalendarGlyph,
  Camera as CameraGlyph,
  CandlestickChart as CandlestickChartGlyph,
  Check as CheckGlyph,
  CheckCircle2 as CheckCircle2Glyph,
  ChevronDown as ChevronDownGlyph,
  ChevronRight as ChevronRightGlyph,
  ChevronUp as ChevronUpGlyph,
  Clock as ClockGlyph,
  Clock3 as Clock3Glyph,
  Copy as CopyGlyph,
  Database as DatabaseGlyph,
  DollarSign as DollarSignGlyph,
  Download as DownloadGlyph,
  Expand as ExpandGlyph,
  ExternalLink as ExternalLinkGlyph,
  Eye as EyeGlyph,
  EyeOff as EyeOffGlyph,
  FileCode as FileCodeGlyph,
  FileCode2 as FileCode2Glyph,
  FileText as FileTextGlyph,
  Globe2 as Globe2Glyph,
  GripVertical as GripVerticalGlyph,
  Info as InfoGlyph,
  Landmark as LandmarkGlyph,
  LayoutGrid as LayoutGridGlyph,
  LineChart as LineChartGlyph,
  ListPlus as ListPlusGlyph,
  Loader2 as Loader2Glyph,
  Lock as LockGlyph,
  Menu as MenuGlyph,
  Minimize2 as Minimize2Glyph,
  Minus as MinusGlyph,
  Moon as MoonGlyph,
  MoreHorizontal as MoreHorizontalGlyph,
  MoreVertical as MoreVerticalGlyph,
  MousePointer2 as MousePointer2Glyph,
  Pause as PauseGlyph,
  Pencil as PencilGlyph,
  Percent as PercentGlyph,
  Play as PlayGlyph,
  Plus as PlusGlyph,
  Radar as RadarGlyph,
  Radio as RadioGlyph,
  RefreshCw as RefreshCwGlyph,
  Repeat as RepeatGlyph,
  RotateCcw as RotateCcwGlyph,
  Save as SaveGlyph,
  Search as SearchGlyph,
  Settings as SettingsGlyph,
  Settings2 as Settings2Glyph,
  Shield as ShieldGlyph,
  ShieldAlert as ShieldAlertGlyph,
  ShieldCheck as ShieldCheckGlyph,
  Sparkles as SparklesGlyph,
  Sun as SunGlyph,
  Tag as TagGlyph,
  Target as TargetGlyph,
  TimerReset as TimerResetGlyph,
  Trash2 as Trash2Glyph,
  TrendingDown as TrendingDownGlyph,
  TrendingUp as TrendingUpGlyph,
  TriangleAlert as TriangleAlertGlyph,
  Upload as UploadGlyph,
  Users as UsersGlyph,
  Wallet as WalletGlyph,
  X as XGlyph,
  Zap as ZapGlyph,
  type LucideIcon,
  type LucideProps,
} from "lucide-react";

export const ICON_SIZES = { sm: 16, md: 20, lg: 24 } as const;
export type IconSize = keyof typeof ICON_SIZES;
export type DsIcon = ForwardRefExoticComponent<
  Omit<LucideProps, "ref"> & RefAttributes<SVGSVGElement>
>;

function defineIcon(Glyph: LucideIcon, displayName: string): DsIcon {
  const Icon = forwardRef<SVGSVGElement, LucideProps>(function DsIcon(
    { size = ICON_SIZES.md, strokeWidth = 1.75, ...props },
    ref,
  ) {
    return (
      <Glyph
        ref={ref}
        size={size}
        strokeWidth={strokeWidth}
        focusable="false"
        {...props}
      />
    );
  });
  Icon.displayName = displayName;
  return Icon;
}

export const Activity = defineIcon(ActivityGlyph, "Activity");
export const AlertCircle = defineIcon(AlertCircleGlyph, "AlertCircle");
export const AlertTriangle = defineIcon(AlertTriangleGlyph, "AlertTriangle");
export const Archive = defineIcon(ArchiveGlyph, "Archive");
export const ArrowDown = defineIcon(ArrowDownGlyph, "ArrowDown");
export const ArrowLeft = defineIcon(ArrowLeftGlyph, "ArrowLeft");
export const ArrowRight = defineIcon(ArrowRightGlyph, "ArrowRight");
export const ArrowUp = defineIcon(ArrowUpGlyph, "ArrowUp");
export const BarChart3 = defineIcon(BarChart3Glyph, "BarChart3");
export const Bell = defineIcon(BellGlyph, "Bell");
export const BellOff = defineIcon(BellOffGlyph, "BellOff");
export const BellRing = defineIcon(BellRingGlyph, "BellRing");
export const Bot = defineIcon(BotGlyph, "Bot");
export const Calendar = defineIcon(CalendarGlyph, "Calendar");
export const Camera = defineIcon(CameraGlyph, "Camera");
export const CandlestickChart = defineIcon(CandlestickChartGlyph, "CandlestickChart");
export const Check = defineIcon(CheckGlyph, "Check");
export const CheckCircle2 = defineIcon(CheckCircle2Glyph, "CheckCircle2");
export const ChevronDown = defineIcon(ChevronDownGlyph, "ChevronDown");
export const ChevronRight = defineIcon(ChevronRightGlyph, "ChevronRight");
export const ChevronUp = defineIcon(ChevronUpGlyph, "ChevronUp");
export const Clock = defineIcon(ClockGlyph, "Clock");
export const Clock3 = defineIcon(Clock3Glyph, "Clock3");
export const Copy = defineIcon(CopyGlyph, "Copy");
export const Database = defineIcon(DatabaseGlyph, "Database");
export const DollarSign = defineIcon(DollarSignGlyph, "DollarSign");
export const Download = defineIcon(DownloadGlyph, "Download");
export const Expand = defineIcon(ExpandGlyph, "Expand");
export const ExternalLink = defineIcon(ExternalLinkGlyph, "ExternalLink");
export const Eye = defineIcon(EyeGlyph, "Eye");
export const EyeOff = defineIcon(EyeOffGlyph, "EyeOff");
export const FileCode = defineIcon(FileCodeGlyph, "FileCode");
export const FileCode2 = defineIcon(FileCode2Glyph, "FileCode2");
export const FileText = defineIcon(FileTextGlyph, "FileText");
export const Globe2 = defineIcon(Globe2Glyph, "Globe2");
export const GripVertical = defineIcon(GripVerticalGlyph, "GripVertical");
export const Info = defineIcon(InfoGlyph, "Info");
export const Landmark = defineIcon(LandmarkGlyph, "Landmark");
export const LayoutGrid = defineIcon(LayoutGridGlyph, "LayoutGrid");
export const LineChart = defineIcon(LineChartGlyph, "LineChart");
export const ListPlus = defineIcon(ListPlusGlyph, "ListPlus");
export const Loader2 = defineIcon(Loader2Glyph, "Loader2");
export const Lock = defineIcon(LockGlyph, "Lock");
export const Menu = defineIcon(MenuGlyph, "Menu");
export const Minimize2 = defineIcon(Minimize2Glyph, "Minimize2");
export const Minus = defineIcon(MinusGlyph, "Minus");
export const Moon = defineIcon(MoonGlyph, "Moon");
export const MoreHorizontal = defineIcon(MoreHorizontalGlyph, "MoreHorizontal");
export const MoreVertical = defineIcon(MoreVerticalGlyph, "MoreVertical");
export const MousePointer2 = defineIcon(MousePointer2Glyph, "MousePointer2");
export const Pause = defineIcon(PauseGlyph, "Pause");
export const Pencil = defineIcon(PencilGlyph, "Pencil");
export const Percent = defineIcon(PercentGlyph, "Percent");
export const Play = defineIcon(PlayGlyph, "Play");
export const Plus = defineIcon(PlusGlyph, "Plus");
export const Radar = defineIcon(RadarGlyph, "Radar");
export const Radio = defineIcon(RadioGlyph, "Radio");
export const RefreshCw = defineIcon(RefreshCwGlyph, "RefreshCw");
export const Repeat = defineIcon(RepeatGlyph, "Repeat");
export const RotateCcw = defineIcon(RotateCcwGlyph, "RotateCcw");
export const Save = defineIcon(SaveGlyph, "Save");
export const Search = defineIcon(SearchGlyph, "Search");
export const Settings = defineIcon(SettingsGlyph, "Settings");
export const Settings2 = defineIcon(Settings2Glyph, "Settings2");
export const Shield = defineIcon(ShieldGlyph, "Shield");
export const ShieldAlert = defineIcon(ShieldAlertGlyph, "ShieldAlert");
export const ShieldCheck = defineIcon(ShieldCheckGlyph, "ShieldCheck");
export const Sparkles = defineIcon(SparklesGlyph, "Sparkles");
export const Sun = defineIcon(SunGlyph, "Sun");
export const Tag = defineIcon(TagGlyph, "Tag");
export const Target = defineIcon(TargetGlyph, "Target");
export const TimerReset = defineIcon(TimerResetGlyph, "TimerReset");
export const Trash2 = defineIcon(Trash2Glyph, "Trash2");
export const TrendingDown = defineIcon(TrendingDownGlyph, "TrendingDown");
export const TrendingUp = defineIcon(TrendingUpGlyph, "TrendingUp");
export const TriangleAlert = defineIcon(TriangleAlertGlyph, "TriangleAlert");
export const Upload = defineIcon(UploadGlyph, "Upload");
export const Users = defineIcon(UsersGlyph, "Users");
export const Wallet = defineIcon(WalletGlyph, "Wallet");
export const X = defineIcon(XGlyph, "X");
export const Zap = defineIcon(ZapGlyph, "Zap");
