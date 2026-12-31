import '../styles/app.css'
import { MentalReset } from './ui/mental-reset'
import SplashCursor from './ui/splash-cursor'
import { UpdateBanner } from './ui/update-banner'
import { useVisualMode } from './ui/use-visual-mode'

export default function App() {
  const visualMode = useVisualMode()

  return (
    <>
      {visualMode === 'mentalreset' ? <MentalReset /> : <SplashCursor />}
      <UpdateBanner />
    </>
  )
}
