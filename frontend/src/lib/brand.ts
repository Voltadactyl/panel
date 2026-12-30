import type { Brand } from "@/lib/api"

/** Brand images live in the Voltadactyl/.github repo, so there is one copy to update. */
export const APP_ICON_URL =
  "https://raw.githubusercontent.com/Voltadactyl/.github/main/img/voltadactyl-app-icon.png"

export function brandName(brand?: Brand): string {
  return brand?.name || "Voltadactyl"
}

export function logoUrl(brand?: Brand): string {
  return brand?.logo ? `/logo?v=${brand.logo}` : APP_ICON_URL
}
