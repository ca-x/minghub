import type { ComponentType } from 'react'
import {
  ActivityIcon as KActivityIcon,
  AppWindowMacIcon as KAppWindowMacIcon,
  AppWindowsIcon as KAppWindowsIcon,
  AppleIcon as KAppleIcon,
  ArrowDownLeftIcon as KArrowDownLeftIcon,
  ArrowDownIcon as KArrowDownIcon,
  ArrowLeftRightIcon as KArrowLeftRightIcon,
  ArrowRightIcon as KArrowRightIcon,
  ArrowUpIcon as KArrowUpIcon,
  ArrowUpRightIcon as KArrowUpRightIcon,
  BookOpenIcon as KBookOpenIcon,
  ChevronDownIcon as KChevronDownIcon,
  CircleAlertIcon as KCircleAlertIcon,
  CircleCheckIcon as KCircleCheckIcon,
  CirclePlusIcon as KCirclePlusIcon,
  CircleXIcon as KCircleXIcon,
  CloudUploadIcon as KCloudUploadIcon,
  CopyIcon as KCopyIcon,
  CrownIcon as KCrownIcon,
  DownloadIcon as KDownloadIcon,
  ExpandIcon as KExpandIcon,
  EyeIcon as KEyeIcon,
  EyeOffIcon as KEyeOffIcon,
  FileLockIcon as KFileLockIcon,
  GlobeIcon as KGlobeIcon,
  HistoryIcon as KHistoryIcon,
  InfoIcon as KInfoIcon,
  KeyIcon as KKeyIcon,
  LanguagesIcon as KLanguagesIcon,
  LeafIcon as KLeafIcon,
  LoaderIcon as KLoaderIcon,
  LogInIcon as KLogInIcon,
  LogOutIcon as KLogOutIcon,
  MenuIcon as KMenuIcon,
  MinimizeIcon as KMinimizeIcon,
  MonitorIcon as KMonitorIcon,
  MoonIcon as KMoonIcon,
  PaletteIcon as KPaletteIcon,
  PencilIcon as KPencilIcon,
  RadioTowerIcon as KRadioTowerIcon,
  RotateCwIcon as KRotateCwIcon,
  RouteIcon as KRouteIcon,
  RouterIcon as KRouterIcon,
  SaveIcon as KSaveIcon,
  ScanQrIcon as KScanQrIcon,
  ScrollIcon as KScrollIcon,
  SearchIcon as KSearchIcon,
  ServerIcon as KServerIcon,
  SettingsIcon as KSettingsIcon,
  ShieldCheckIcon as KShieldCheckIcon,
  SmartphoneIcon as KSmartphoneIcon,
  SparklesIcon as KSparklesIcon,
  SunIcon as KSunIcon,
  TerminalIcon as KTerminalIcon,
  TrashIcon as KTrashIcon,
  UserMinusIcon as KUserMinusIcon,
  UserPlusIcon as KUserPlusIcon,
  UserRoundIcon as KUserRoundIcon,
  UserXIcon as KUserXIcon,
  UsersIcon as KUsersIcon,
} from 'kubai-icons-react/line'

type KubaiIcon = ComponentType<Record<string, unknown>>

function icon(Component: KubaiIcon) {
  return function Icon({ size = 18, trigger = 'auto', strokeWidth = 1.8, ...props }: Record<string, unknown>) {
    return (
      <Component
        aria-hidden={props.title || props['aria-label'] ? undefined : true}
        size={size}
        trigger={trigger}
        strokeWidth={strokeWidth}
        {...props}
      />
    )
  }
}

export const ActivityIcon = icon(KActivityIcon)
export const AppWindowMacIcon = icon(KAppWindowMacIcon)
export const AppWindowsIcon = icon(KAppWindowsIcon)
export const AppleIcon = icon(KAppleIcon)
export const ArrowDownLeftIcon = icon(KArrowDownLeftIcon)
export const ArrowDownIcon = icon(KArrowDownIcon)
export const ArrowLeftRightIcon = icon(KArrowLeftRightIcon)
export const ArrowRightIcon = icon(KArrowRightIcon)
export const ArrowUpIcon = icon(KArrowUpIcon)
export const ArrowUpCircleIcon = icon(KSparklesIcon)
export const ArrowUpRightIcon = icon(KArrowUpRightIcon)
export const AuditIcon = icon(KScrollIcon)
export const BookOpenIcon = icon(KBookOpenIcon)
export const CheckIcon = icon(KCircleCheckIcon)
export const ChevronDownIcon = icon(KChevronDownIcon)
export const CircleAlertIcon = icon(KCircleAlertIcon)
export const CloseIcon = icon(KCircleXIcon)
export const CopyIcon = icon(KCopyIcon)
export const CrownIcon = icon(KCrownIcon)
export const DownloadIcon = icon(KDownloadIcon)
export const EditIcon = icon(KPencilIcon)
export const ExpandIcon = icon(KExpandIcon)
export const EyeIcon = icon(KEyeIcon)
export const EyeOffIcon = icon(KEyeOffIcon)
export const FileClockIcon = icon(KHistoryIcon)
export const FileLockIcon = icon(KFileLockIcon)
export const GlobeIcon = icon(KGlobeIcon)
export const InfoIcon = icon(KInfoIcon)
export const KeyIcon = icon(KKeyIcon)
export const LeafIcon = icon(KLeafIcon)
export const LoaderIcon = icon(KLoaderIcon)
export const LoginIcon = icon(KLogInIcon)
export const LogoutIcon = icon(KLogOutIcon)
export const MenuIcon = icon(KMenuIcon)
export const MinimizeIcon = icon(KMinimizeIcon)
export const MonitorIcon = icon(KMonitorIcon)
export const MoonIcon = icon(KMoonIcon)
export const PaletteIcon = icon(KPaletteIcon)
export const PlusIcon = icon(KCirclePlusIcon)
export const QrCodeIcon = icon(KScanQrIcon)
export const RadioTowerIcon = icon(KRadioTowerIcon)
export const RefreshIcon = icon(KRotateCwIcon)
export const RouteIcon = icon(KRouteIcon)
export const RouterIcon = icon(KRouterIcon)
export const SaveIcon = icon(KSaveIcon)
export const SearchIcon = icon(KSearchIcon)
export const ServerIcon = icon(KServerIcon)
export const SettingsIcon = icon(KSettingsIcon)
export const ShieldCheckIcon = icon(KShieldCheckIcon)
export const SmartphoneIcon = icon(KSmartphoneIcon)
export const SunIcon = icon(KSunIcon)
export const TerminalIcon = icon(KTerminalIcon)
export const TrashIcon = icon(KTrashIcon)
export const TranslateIcon = icon(KLanguagesIcon)
export const UploadIcon = icon(KCloudUploadIcon)
export const UserCircleIcon = icon(KUserRoundIcon)
export const UserMinusIcon = icon(KUserMinusIcon)
export const UserPlusIcon = icon(KUserPlusIcon)
export const UserXIcon = icon(KUserXIcon)
export const UsersIcon = icon(KUsersIcon)
