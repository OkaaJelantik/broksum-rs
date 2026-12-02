import { BrowserRouter, Route, Routes } from 'react-router-dom';
import { QuickSearchModal } from './components/QuickSearchModal';
import { TopBar } from './components/TopBar';
import { OlapProvider } from './context/OlapContext';
import { MarketExplorerPage } from './pages/MarketExplorerPage';
import { PipelineHealthPage } from './pages/PipelineHealthPage';
import { RadarAnomaliPage } from './pages/RadarAnomaliPage';
import { StockDashboardPage } from './pages/StockDashboardPage';

export function App() {
  return (
    <BrowserRouter>
      <OlapProvider>
        <div className="min-h-screen flex flex-col" style={{ backgroundColor: 'var(--bg-canvas)' }}>
          <TopBar />
          <QuickSearchModal />
          <div className="flex-1">
            <Routes>
              <Route path="/" element={<StockDashboardPage />} />
              <Route path="/stocks/:code" element={<StockDashboardPage />} />
              <Route path="/radar" element={<RadarAnomaliPage />} />
              <Route path="/market" element={<MarketExplorerPage />} />
              <Route path="/health" element={<PipelineHealthPage />} />
              <Route path="*" element={<StockDashboardPage />} />
            </Routes>
          </div>
        </div>
      </OlapProvider>
    </BrowserRouter>
  );
}

export default App;
